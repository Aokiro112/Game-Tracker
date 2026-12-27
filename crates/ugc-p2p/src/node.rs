use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use futures::StreamExt;
use libp2p::autonat;
use libp2p::dcutr;
use libp2p::identify;
use libp2p::identity::Keypair;
use libp2p::kad;
use libp2p::mdns;
use libp2p::multiaddr::Protocol;
use libp2p::noise;
use libp2p::ping;
use libp2p::request_response::{self, OutboundRequestId, ProtocolSupport, ResponseChannel};
use libp2p::swarm::behaviour::toggle::Toggle;
use libp2p::swarm::SwarmEvent;
use libp2p::tcp;
use libp2p::yamux;
use libp2p::{Multiaddr, PeerId, SwarmBuilder};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};
use ugc_core::social::{verify_discovery_record, SignedDiscoveryRecord};

use crate::behaviour::{UgcBehaviour, UgcBehaviourEvent};
use crate::protocol::{UgcWireCodec, WireEnvelope};

const MAX_BOUNDED_CHANNEL: usize = 128;
const MAX_ACTIVE_CONNECTIONS: usize = 64;
const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(60);
const RATE_LIMIT_MAX_MSGS: usize = 45;

/// Default community IPFS/libp2p bootstrap peers (used ONLY for Kademlia routing & NAT checks;
/// gaming history and personal profiles are never sent to bootstrap peers).
pub const DEFAULT_BOOTSTRAP_PEERS: &[&str] = &[
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmNnooDu7bfjPFoTZYxMNLWUQJyrVwtbZg5gBMjTezGAJN",
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmQCU2EcMqAqQPR2i9bChDtGNJchTbq5TbXJJ16u19uLTa",
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmbLHAnMoJPWSCR5Zhtx6BHJX9KiKNN6tpvbUcqanj75Nb",
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmcZf59bWwK5XFi76CZX8cbJ4BhTzzA3gU1ZjYZcYW3dwt",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct P2pConfig {
    pub bootstrap_peers: Vec<String>,
    pub relay_peers: Vec<String>,
    pub mdns_enabled: bool,
    pub dht_discovery_enabled: bool,
    pub listen_addrs: Vec<String>,
}

impl Default for P2pConfig {
    fn default() -> Self {
        Self {
            bootstrap_peers: DEFAULT_BOOTSTRAP_PEERS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            relay_peers: Vec::new(),
            mdns_enabled: true,
            dht_discovery_enabled: false,
            listen_addrs: vec![
                "/ip4/0.0.0.0/udp/0/quic-v1".to_string(),
                "/ip4/0.0.0.0/tcp/0".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct P2pNetworkStatus {
    pub running: bool,
    pub local_peer_id: Option<String>,
    pub nat_status: String,
    pub listen_addrs: Vec<String>,
    pub external_addrs: Vec<String>,
    pub relay_reservations: Vec<String>,
    pub connected_peers: Vec<ConnectedPeerInfo>,
    pub dht_routing_peers: usize,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedPeerInfo {
    pub peer_id: String,
    pub transport_mode: String,
    pub remote_addr: String,
}

pub enum P2pCommand {
    DialPeer {
        peer_id: PeerId,
        addrs: Vec<Multiaddr>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    SendRequest {
        peer_id: PeerId,
        addrs: Vec<Multiaddr>,
        envelope: WireEnvelope,
        reply: oneshot::Sender<Result<OutboundRequestId, String>>,
    },
    Respond {
        channel: ResponseChannel<WireEnvelope>,
        envelope: WireEnvelope,
    },
    PublishDiscoveryRecord {
        record: SignedDiscoveryRecord,
    },
    LookupUsername {
        username: String,
        reply: oneshot::Sender<Result<SignedDiscoveryRecord, String>>,
    },
    LookupPeerRecord {
        peer_id: String,
        reply: oneshot::Sender<Result<SignedDiscoveryRecord, String>>,
    },
    SetBlockedPeers {
        blocked: HashSet<String>,
    },
    GetStatus {
        reply: oneshot::Sender<P2pNetworkStatus>,
    },
    Shutdown,
}

pub enum P2pIncomingEvent {
    InboundRequest {
        peer_id: String,
        envelope: WireEnvelope,
        channel: ResponseChannel<WireEnvelope>,
    },
    OutboundResponse {
        request_id: OutboundRequestId,
        peer_id: String,
        envelope: WireEnvelope,
    },
    OutboundFailure {
        request_id: OutboundRequestId,
        peer_id: String,
        error: String,
    },
    PeerTransportUpdated {
        peer_id: String,
        transport_mode: String,
        addrs: Vec<String>,
    },
    PeerDisconnected {
        peer_id: String,
    },
    MdnsDiscovered {
        peer_id: String,
        addrs: Vec<String>,
    },
}

#[derive(Clone)]
pub struct P2pNodeHandle {
    cmd_tx: mpsc::Sender<P2pCommand>,
    local_peer_id: PeerId,
}

impl P2pNodeHandle {
    pub fn local_peer_id(&self) -> PeerId {
        self.local_peer_id
    }

    pub async fn status(&self) -> Result<P2pNetworkStatus, String> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(P2pCommand::GetStatus { reply: tx })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())?;
        rx.await
            .map_err(|_| "P2P status channel closed".to_string())
    }

    pub async fn dial_peer(&self, peer_id: PeerId, addrs: Vec<Multiaddr>) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(P2pCommand::DialPeer {
                peer_id,
                addrs,
                reply: tx,
            })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())?;
        rx.await.map_err(|_| "P2P dial cancelled".to_string())?
    }

    pub async fn send_request(
        &self,
        peer_id: PeerId,
        addrs: Vec<Multiaddr>,
        envelope: WireEnvelope,
    ) -> Result<OutboundRequestId, String> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(P2pCommand::SendRequest {
                peer_id,
                addrs,
                envelope,
                reply: tx,
            })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())?;
        rx.await.map_err(|_| "P2P request cancelled".to_string())?
    }

    pub async fn respond(
        &self,
        channel: ResponseChannel<WireEnvelope>,
        envelope: WireEnvelope,
    ) -> Result<(), String> {
        self.cmd_tx
            .send(P2pCommand::Respond { channel, envelope })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())
    }

    pub async fn publish_discovery_record(&self, record: SignedDiscoveryRecord) -> Result<(), String> {
        self.cmd_tx
            .send(P2pCommand::PublishDiscoveryRecord { record })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())
    }

    pub async fn lookup_username(&self, username: String) -> Result<SignedDiscoveryRecord, String> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(P2pCommand::LookupUsername {
                username,
                reply: tx,
            })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())?;
        rx.await
            .map_err(|_| "DHT username lookup cancelled".to_string())?
    }

    pub async fn lookup_peer_record(&self, peer_id: String) -> Result<SignedDiscoveryRecord, String> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(P2pCommand::LookupPeerRecord { peer_id, reply: tx })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())?;
        rx.await
            .map_err(|_| "DHT peer lookup cancelled".to_string())?
    }

    pub async fn set_blocked_peers(&self, blocked: HashSet<String>) -> Result<(), String> {
        self.cmd_tx
            .send(P2pCommand::SetBlockedPeers { blocked })
            .await
            .map_err(|_| "P2P swarm is not running".to_string())
    }

    pub async fn shutdown(&self) {
        let _ = self.cmd_tx.send(P2pCommand::Shutdown).await;
    }
}

pub fn libp2p_keypair_from_signing_key(signing_key: &SigningKey) -> Result<Keypair, String> {
    let mut secret = signing_key.to_bytes();
    Keypair::ed25519_from_bytes(&mut secret)
        .map_err(|e| format!("failed converting Ed25519 key to libp2p keypair: {e}"))
}

pub fn kad_username_key(username: &str) -> kad::RecordKey {
    let norm = username.trim().trim_start_matches('@').to_ascii_lowercase();
    kad::RecordKey::new(&format!("ugc:user:{norm}"))
}

pub fn kad_peer_key(peer_id: &str) -> kad::RecordKey {
    kad::RecordKey::new(&format!("ugc:peer:{peer_id}"))
}

pub async fn start_p2p_node(
    signing_key: &SigningKey,
    config: P2pConfig,
    initial_blocked: HashSet<String>,
) -> Result<(P2pNodeHandle, mpsc::Receiver<P2pIncomingEvent>), String> {
    let keypair = libp2p_keypair_from_signing_key(signing_key)?;
    let local_peer_id = PeerId::from(keypair.public());

    let mut swarm = SwarmBuilder::with_existing_identity(keypair)
        .with_tokio()
        .with_tcp(
            tcp::Config::default().nodelay(true),
            noise::Config::new,
            yamux::Config::default,
        )
        .map_err(|e| format!("TCP transport init error: {e}"))?
        .with_quic()
        .with_dns()
        .map_err(|e| format!("DNS transport init error: {e}"))?
        .with_relay_client(noise::Config::new, yamux::Config::default)
        .map_err(|e| format!("Relay client init error: {e}"))?
        .with_behaviour(|keypair, relay_client| {
            let pid = keypair.public().to_peer_id();
            let mut kad_cfg = kad::Config::new(kad::PROTOCOL_NAME);
            kad_cfg.set_query_timeout(Duration::from_secs(20));
            let kad_store = kad::store::MemoryStore::new(pid);
            let mut kad_beh = kad::Behaviour::with_config(pid, kad_store, kad_cfg);
            kad_beh.set_mode(Some(kad::Mode::Client));

            let mdns_beh = if config.mdns_enabled {
                Toggle::from(
                    mdns::tokio::Behaviour::new(mdns::Config::default(), pid).ok(),
                )
            } else {
                Toggle::from(None)
            };

            let sync = request_response::Behaviour::new(
                [(UgcWireCodec::protocol(), ProtocolSupport::Full)],
                request_response::Config::default()
                    .with_request_timeout(Duration::from_secs(15)),
            );

            Ok(UgcBehaviour {
                relay_client,
                dcutr: dcutr::Behaviour::new(pid),
                autonat: autonat::Behaviour::new(pid, autonat::Config::default()),
                identify: identify::Behaviour::new(identify::Config::new(
                    "/ugc/id/1.0.0".to_string(),
                    keypair.public(),
                )),
                kad: kad_beh,
                mdns: mdns_beh,
                ping: ping::Behaviour::new(ping::Config::default()),
                sync,
            })
        })
        .map_err(|e| format!("Behaviour init error: {e}"))?
        .with_swarm_config(|cfg| cfg.with_idle_connection_timeout(Duration::from_secs(60)))
        .build();

    for addr_str in &config.listen_addrs {
        if let Ok(addr) = addr_str.parse::<Multiaddr>() {
            if let Err(e) = swarm.listen_on(addr.clone()) {
                tracing::warn!("P2P listen error on {addr}: {e}");
            }
        }
    }

    // Add configured bootstrap peers to Kademlia and dial them to join the DHT.
    for addr_str in &config.bootstrap_peers {
        if let Ok(mut addr) = addr_str.parse::<Multiaddr>() {
            if let Some(Protocol::P2p(peer_id)) = addr.pop() {
                swarm.behaviour_mut().kad.add_address(&peer_id, addr.clone());
                let _ = swarm.dial(addr.with(Protocol::P2p(peer_id)));
            }
        }
    }
    if !config.bootstrap_peers.is_empty() {
        let _ = swarm.behaviour_mut().kad.bootstrap();
    }

    // Reserve Circuit Relay v2 slots on configured relay peers so NATted peers can reach us.
    for relay_str in &config.relay_peers {
        if let Ok(relay_addr) = relay_str.parse::<Multiaddr>() {
            let circuit_addr = relay_addr.with(Protocol::P2pCircuit);
            if let Err(e) = swarm.listen_on(circuit_addr.clone()) {
                tracing::warn!("Relay reservation error on {circuit_addr}: {e}");
            }
        }
    }

    let (cmd_tx, mut cmd_rx) = mpsc::channel::<P2pCommand>(MAX_BOUNDED_CHANNEL);
    let (evt_tx, evt_rx) = mpsc::channel::<P2pIncomingEvent>(MAX_BOUNDED_CHANNEL);

    tokio::spawn(async move {
        let mut blocked = initial_blocked;
        let mut listen_addrs: Vec<String> = Vec::new();
        let mut external_addrs: Vec<String> = Vec::new();
        let mut relay_reservations: Vec<String> = Vec::new();
        let mut nat_status = "Unknown".to_string();
        let mut last_error: Option<String> = None;
        let mut connected: HashMap<PeerId, ConnectedPeerInfo> = HashMap::new();
        let mut pending_kad_lookups: HashMap<
            kad::QueryId,
            oneshot::Sender<Result<SignedDiscoveryRecord, String>>,
        > = HashMap::new();
        let mut rate_windows: HashMap<PeerId, Vec<Instant>> = HashMap::new();

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break; };
                    match cmd {
                        P2pCommand::Shutdown => break,
                        P2pCommand::SetBlockedPeers { blocked: next } => {
                            blocked = next;
                            for pid_str in &blocked {
                                if let Ok(pid) = pid_str.parse::<PeerId>() {
                                    let _ = swarm.disconnect_peer_id(pid);
                                    connected.remove(&pid);
                                }
                            }
                        }
                        P2pCommand::GetStatus { reply } => {
                            let dht_routing_peers = swarm
                                .behaviour_mut()
                                .kad
                                .kbuckets()
                                .map(|b| b.num_entries())
                                .sum();
                            let _ = reply.send(P2pNetworkStatus {
                                running: true,
                                local_peer_id: Some(local_peer_id.to_string()),
                                nat_status: nat_status.clone(),
                                listen_addrs: listen_addrs.clone(),
                                external_addrs: external_addrs.clone(),
                                relay_reservations: relay_reservations.clone(),
                                connected_peers: connected.values().cloned().collect(),
                                dht_routing_peers,
                                last_error: last_error.clone(),
                            });
                        }
                        P2pCommand::DialPeer { peer_id, addrs, reply } => {
                            if blocked.contains(&peer_id.to_string()) {
                                let _ = reply.send(Err("peer is blocked".to_string()));
                                continue;
                            }
                            if connected.len() >= MAX_ACTIVE_CONNECTIONS && !connected.contains_key(&peer_id) {
                                let _ = reply.send(Err("connection limit reached".to_string()));
                                continue;
                            }
                            for addr in &addrs {
                                swarm.add_peer_address(peer_id, addr.clone());
                            }
                            let res = dial_with_addrs(&mut swarm, peer_id, &addrs);
                            let _ = reply.send(res);
                        }
                        P2pCommand::SendRequest { peer_id, addrs, envelope, reply } => {
                            if blocked.contains(&peer_id.to_string()) {
                                let _ = reply.send(Err("peer is blocked".to_string()));
                                continue;
                            }
                            for addr in &addrs {
                                swarm.add_peer_address(peer_id, addr.clone());
                            }
                            if !connected.contains_key(&peer_id) {
                                if let Err(e) = dial_with_addrs(&mut swarm, peer_id, &addrs) {
                                    tracing::debug!("dial hint before send_request failed: {e}");
                                }
                            }
                            let id = swarm.behaviour_mut().sync.send_request(&peer_id, envelope);
                            let _ = reply.send(Ok(id));
                        }
                        P2pCommand::Respond { channel, envelope } => {
                            let _ = swarm.behaviour_mut().sync.send_response(channel, envelope);
                        }
                        P2pCommand::PublishDiscoveryRecord { record } => {
                            if let Ok(bytes) = serde_json::to_vec(&record) {
                                if let Some(ref uname) = record.username {
                                    let rec = kad::Record {
                                        key: kad_username_key(uname),
                                        value: bytes.clone(),
                                        publisher: Some(local_peer_id),
                                        expires: None,
                                    };
                                    let _ = swarm.behaviour_mut().kad.put_record(rec, kad::Quorum::One);
                                }
                                let peer_rec = kad::Record {
                                    key: kad_peer_key(&record.peer_id),
                                    value: bytes,
                                    publisher: Some(local_peer_id),
                                    expires: None,
                                };
                                let _ = swarm.behaviour_mut().kad.put_record(peer_rec, kad::Quorum::One);
                            }
                        }
                        P2pCommand::LookupUsername { username, reply } => {
                            let qid = swarm.behaviour_mut().kad.get_record(kad_username_key(&username));
                            pending_kad_lookups.insert(qid, reply);
                        }
                        P2pCommand::LookupPeerRecord { peer_id, reply } => {
                            let qid = swarm.behaviour_mut().kad.get_record(kad_peer_key(&peer_id));
                            pending_kad_lookups.insert(qid, reply);
                        }
                    }
                }
                event = swarm.select_next_some() => {
                    match event {
                        SwarmEvent::NewListenAddr { address, .. } => {
                            let s = address.to_string();
                            if s.contains("p2p-circuit") {
                                if !relay_reservations.contains(&s) {
                                    relay_reservations.push(s.clone());
                                }
                            } else if !listen_addrs.contains(&s) && listen_addrs.len() < 16 {
                                listen_addrs.push(s);
                            }
                        }
                        SwarmEvent::ExternalAddrConfirmed { address } => {
                            let s = address.to_string();
                            if !external_addrs.contains(&s) && external_addrs.len() < 16 {
                                external_addrs.push(s);
                            }
                        }
                        SwarmEvent::ConnectionEstablished { peer_id, endpoint, .. } => {
                            if blocked.contains(&peer_id.to_string()) || connected.len() >= MAX_ACTIVE_CONNECTIONS {
                                let _ = swarm.disconnect_peer_id(peer_id);
                                continue;
                            }
                            let remote_addr = endpoint.get_remote_address().to_string();
                            let mode = if remote_addr.contains("p2p-circuit") {
                                "relayed".to_string()
                            } else {
                                "direct".to_string()
                            };
                            connected.insert(peer_id, ConnectedPeerInfo {
                                peer_id: peer_id.to_string(),
                                transport_mode: mode.clone(),
                                remote_addr: remote_addr.clone(),
                            });
                            let _ = evt_tx.try_send(P2pIncomingEvent::PeerTransportUpdated {
                                peer_id: peer_id.to_string(),
                                transport_mode: mode,
                                addrs: vec![remote_addr],
                            });
                        }
                        SwarmEvent::ConnectionClosed { peer_id, num_established, .. } => {
                            if num_established == 0 {
                                connected.remove(&peer_id);
                                let _ = evt_tx.try_send(P2pIncomingEvent::PeerDisconnected {
                                    peer_id: peer_id.to_string(),
                                });
                            }
                        }
                        SwarmEvent::OutgoingConnectionError { peer_id, error, .. } => {
                            if let Some(pid) = peer_id {
                                last_error = Some(format!("Connection to {pid} failed: {error}"));
                            }
                        }
                        SwarmEvent::Behaviour(UgcBehaviourEvent::Identify(identify::Event::Received { peer_id, info, .. })) => {
                            for addr in info.listen_addrs {
                                swarm.behaviour_mut().kad.add_address(&peer_id, addr);
                            }
                        }
                        SwarmEvent::Behaviour(UgcBehaviourEvent::Autonat(autonat::Event::StatusChanged { new, .. })) => {
                            nat_status = match new {
                                autonat::NatStatus::Public(_) => "Public".to_string(),
                                autonat::NatStatus::Private => "Private (NAT)".to_string(),
                                autonat::NatStatus::Unknown => "Unknown".to_string(),
                            };
                        }
                        SwarmEvent::Behaviour(UgcBehaviourEvent::Dcutr(dcutr::Event { remote_peer_id, result })) => {
                            match result {
                                Ok(_) => {
                                    if let Some(info) = connected.get_mut(&remote_peer_id) {
                                        info.transport_mode = "direct".to_string();
                                    }
                                    let _ = evt_tx.try_send(P2pIncomingEvent::PeerTransportUpdated {
                                        peer_id: remote_peer_id.to_string(),
                                        transport_mode: "direct".to_string(),
                                        addrs: Vec::new(),
                                    });
                                }
                                Err(e) => {
                                    tracing::debug!("DCUtR upgrade for {remote_peer_id} fell back to relay: {e}");
                                }
                            }
                        }
                        SwarmEvent::Behaviour(UgcBehaviourEvent::Mdns(mdns::Event::Discovered(list))) => {
                            for (pid, addr) in list {
                                if blocked.contains(&pid.to_string()) {
                                    continue;
                                }
                                swarm.add_peer_address(pid, addr.clone());
                                swarm.behaviour_mut().kad.add_address(&pid, addr.clone());
                                let _ = evt_tx.try_send(P2pIncomingEvent::MdnsDiscovered {
                                    peer_id: pid.to_string(),
                                    addrs: vec![addr.to_string()],
                                });
                            }
                        }
                        SwarmEvent::Behaviour(UgcBehaviourEvent::Kad(kad::Event::OutboundQueryProgressed {
                            id,
                            result: kad::QueryResult::GetRecord(res),
                            ..
                        })) => {
                            if let Some(reply) = pending_kad_lookups.remove(&id) {
                                match res {
                                    Ok(kad::GetRecordOk::FoundRecord(peer_rec)) => {
                                        match serde_json::from_slice::<SignedDiscoveryRecord>(&peer_rec.record.value) {
                                            Ok(parsed) => {
                                                if let Err(e) = verify_discovery_record(&parsed) {
                                                    let _ = reply.send(Err(format!("invalid signed DHT record: {e}")));
                                                } else {
                                                    let _ = reply.send(Ok(parsed));
                                                }
                                            }
                                            Err(e) => {
                                                let _ = reply.send(Err(format!("malformed DHT discovery record: {e}")));
                                            }
                                        }
                                    }
                                    Ok(_) => {
                                        let _ = reply.send(Err("user record not found on DHT".to_string()));
                                    }
                                    Err(e) => {
                                        let _ = reply.send(Err(format!("DHT lookup failed: {e:?}")));
                                    }
                                }
                            }
                        }
                        SwarmEvent::Behaviour(UgcBehaviourEvent::Sync(request_response::Event::Message {
                            peer,
                            message,
                            ..
                        })) => {
                            let peer_str = peer.to_string();
                            if blocked.contains(&peer_str) {
                                let _ = swarm.disconnect_peer_id(peer);
                                continue;
                            }
                            if !allow_rate_limit(&mut rate_windows, peer) {
                                tracing::warn!("rate-limited inbound messages from {peer_str}");
                                continue;
                            }
                            match message {
                                request_response::Message::Request { request, channel, .. } => {
                                    if let Err(e) = request.verify(Some(&peer_str)) {
                                        tracing::warn!("rejected unverified request from {peer_str}: {e}");
                                        continue;
                                    }
                                    let _ = evt_tx.try_send(P2pIncomingEvent::InboundRequest {
                                        peer_id: peer_str,
                                        envelope: request,
                                        channel,
                                    });
                                }
                                request_response::Message::Response { request_id, response } => {
                                    if let Err(e) = response.verify(Some(&peer_str)) {
                                        let _ = evt_tx.try_send(P2pIncomingEvent::OutboundFailure {
                                            request_id,
                                            peer_id: peer_str,
                                            error: format!("invalid response signature: {e}"),
                                        });
                                        continue;
                                    }
                                    let _ = evt_tx.try_send(P2pIncomingEvent::OutboundResponse {
                                        request_id,
                                        peer_id: peer_str,
                                        envelope: response,
                                    });
                                }
                            }
                        }
                        SwarmEvent::Behaviour(UgcBehaviourEvent::Sync(request_response::Event::OutboundFailure {
                            peer,
                            request_id,
                            error,
                            ..
                        })) => {
                            let _ = evt_tx.try_send(P2pIncomingEvent::OutboundFailure {
                                request_id,
                                peer_id: peer.to_string(),
                                error: format!("{error:?}"),
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
    });

    Ok((
        P2pNodeHandle {
            cmd_tx,
            local_peer_id,
        },
        evt_rx,
    ))
}

fn dial_with_addrs(
    swarm: &mut libp2p::Swarm<UgcBehaviour>,
    peer_id: PeerId,
    addrs: &[Multiaddr],
) -> Result<(), String> {
    if addrs.is_empty() {
        swarm.dial(peer_id).map_err(|e| e.to_string())
    } else {
        for addr in addrs {
            let full = if addr.iter().any(|p| matches!(p, Protocol::P2p(_))) {
                addr.clone()
            } else {
                addr.clone().with(Protocol::P2p(peer_id))
            };
            if swarm.dial(full).is_ok() {
                return Ok(());
            }
        }
        swarm.dial(peer_id).map_err(|e| e.to_string())
    }
}

fn allow_rate_limit(windows: &mut HashMap<PeerId, Vec<Instant>>, peer: PeerId) -> bool {
    let now = Instant::now();
    let list = windows.entry(peer).or_default();
    list.retain(|t| now.saturating_duration_since(*t) <= RATE_LIMIT_WINDOW);
    if list.len() >= RATE_LIMIT_MAX_MSGS {
        return false;
    }
    list.push(now);
    true
}
