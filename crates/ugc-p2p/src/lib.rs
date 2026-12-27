pub mod behaviour;
pub mod node;
pub mod protocol;

pub use libp2p::request_response::OutboundRequestId;
pub use node::{
    kad_peer_key, kad_username_key, libp2p_keypair_from_signing_key, start_p2p_node,
    ConnectedPeerInfo, P2pCommand, P2pConfig, P2pIncomingEvent, P2pNetworkStatus, P2pNodeHandle,
};
pub use protocol::{WireEnvelope, WirePayload, MAX_WIRE_FRAME_BYTES, UGC_SYNC_PROTOCOL};

#[cfg(test)]
mod tests {
    use super::*;
    use libp2p::Multiaddr;
    use std::collections::HashSet;
    use ugc_core::identity::{derive_libp2p_peer_id, generate_signing_key};

    #[test]
    fn peer_id_matches_ugc_core_derivation() {
        let sk = generate_signing_key();
        let expected = derive_libp2p_peer_id(&sk.verifying_key());
        let kp = libp2p_keypair_from_signing_key(&sk).unwrap();
        let libp2p_pid = libp2p::PeerId::from(kp.public()).to_string();
        assert_eq!(expected, libp2p_pid);
    }

    #[tokio::test]
    async fn two_nodes_authenticate_and_exchange_signed_envelopes() {
        let sk_a = generate_signing_key();
        let sk_b = generate_signing_key();

        let cfg = P2pConfig {
            bootstrap_peers: Vec::new(),
            relay_peers: Vec::new(),
            mdns_enabled: false,
            dht_discovery_enabled: false,
            listen_addrs: vec!["/ip4/127.0.0.1/tcp/0".to_string()],
        };

        let (node_a, mut rx_a) = start_p2p_node(&sk_a, cfg.clone(), HashSet::new())
            .await
            .unwrap();
        let (node_b, mut rx_b) = start_p2p_node(&sk_b, cfg, HashSet::new())
            .await
            .unwrap();

        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        let status_b = node_b.status().await.unwrap();
        assert!(!status_b.listen_addrs.is_empty());
        let addr_b: Multiaddr = status_b.listen_addrs[0].parse().unwrap();

        let req_env = WireEnvelope::sign_new(&sk_a, WirePayload::PingStatus).unwrap();
        let req_id = node_a
            .send_request(node_b.local_peer_id(), vec![addr_b], req_env)
            .await
            .unwrap();

        let mut got_ping = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(evt)) =
                tokio::time::timeout(std::time::Duration::from_millis(300), rx_b.recv()).await
            {
                if let P2pIncomingEvent::InboundRequest {
                    peer_id,
                    envelope,
                    channel,
                } = evt
                {
                    assert_eq!(peer_id, node_a.local_peer_id().to_string());
                    assert!(matches!(envelope.payload, WirePayload::PingStatus));
                    let resp = WireEnvelope::sign_new(
                        &sk_b,
                        WirePayload::PongStatus {
                            display_name: "Aditya".to_string(),
                            currently_playing_title: Some("Elden Ring".to_string()),
                            snapshot_version: 3,
                        },
                    )
                    .unwrap();
                    node_b.respond(channel, resp).await.unwrap();
                    got_ping = true;
                    break;
                }
            }
        }
        assert!(got_ping, "Node B should receive signed PingStatus from Node A");

        let mut got_pong = false;
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(evt)) =
                tokio::time::timeout(std::time::Duration::from_millis(300), rx_a.recv()).await
            {
                if let P2pIncomingEvent::OutboundResponse {
                    request_id,
                    envelope,
                    ..
                } = evt
                {
                    assert_eq!(request_id, req_id);
                    if let WirePayload::PongStatus { display_name, .. } = envelope.payload {
                        assert_eq!(display_name, "Aditya");
                        got_pong = true;
                        break;
                    }
                }
            }
        }
        assert!(got_pong, "Node A should receive verified PongStatus from Node B");

        node_a.shutdown().await;
        node_b.shutdown().await;
    }

    #[test]
    fn wire_envelope_rejects_tampering_spoofing_and_expired_timestamps() {
        let sk_a = generate_signing_key();
        let sk_b = generate_signing_key();
        let peer_a = derive_libp2p_peer_id(&sk_a.verifying_key());
        let peer_b = derive_libp2p_peer_id(&sk_b.verifying_key());

        let env = WireEnvelope::sign_new(&sk_a, WirePayload::PingStatus).unwrap();
        assert!(env.verify(Some(&peer_a)).is_ok());

        // Spoofed remote PeerId must fail
        assert!(env.verify(Some(&peer_b)).is_err());

        // Tampered payload must fail signature check
        let mut tampered = env.clone();
        tampered.payload = WirePayload::RevokeAccess;
        assert!(tampered.verify(Some(&peer_a)).is_err());

        // Expired timestamp outside replay window must fail
        let mut expired = env;
        expired.sent_at_utc = chrono::Utc::now() - chrono::Duration::hours(1);
        assert!(expired.verify(Some(&peer_a)).is_err());
    }

    #[tokio::test]
    #[ignore = "requires live internet access to probe public bootstrap and relay peers"]
    async fn live_probe_bootstrap_and_relay_support() {
        use std::time::Duration;
        use ugc_core::social::build_signed_discovery_record;

        let sk = generate_signing_key();
        let cfg = P2pConfig::default();
        let (node, _rx) = start_p2p_node(&sk, cfg, HashSet::new()).await.unwrap();

        for i in 0..8 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let st = node.status().await.unwrap();
            println!(
                "[{}s] nat={} connected={} dht_peers={} listen={:?} ext={:?} relays={:?} err={:?}",
                (i + 1) * 2,
                st.nat_status,
                st.connected_peers.len(),
                st.dht_routing_peers,
                st.listen_addrs,
                st.external_addrs,
                st.relay_reservations,
                st.last_error
            );
            if i == 2 {
                let rec = build_signed_discovery_record(
                    &sk,
                    Some("probe_test_user".to_string()),
                    st.listen_addrs.clone(),
                    1,
                )
                .unwrap();
                let _ = node.publish_discovery_record(rec).await;
                let res = node.lookup_username("probe_test_user".to_string()).await;
                println!("DHT lookup result: {:?}", res);
            }
        }
        node.shutdown().await;
    }

    #[tokio::test]
    #[ignore = "requires live internet access to test cross-router delivery over public Circuit Relay v2"]
    async fn live_two_nodes_deliver_friend_request_via_public_relay() {
        use std::time::Duration;
        use ugc_core::social::sign_friend_request;

        let sk_a = generate_signing_key();
        let sk_b = generate_signing_key();
        let cfg = P2pConfig {
            mdns_enabled: false,
            ..P2pConfig::default()
        };

        let (node_b, mut rx_b) = start_p2p_node(&sk_b, cfg.clone(), HashSet::new())
            .await
            .unwrap();

        // Wait up to 12s for Node B to acquire a public /p2p-circuit relay reservation
        let mut relay_addrs_b: Vec<Multiaddr> = Vec::new();
        for _ in 0..24 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let st = node_b.status().await.unwrap();
            if !st.relay_reservations.is_empty() {
                relay_addrs_b = st
                    .relay_reservations
                    .iter()
                    .filter_map(|s| s.parse().ok())
                    .collect();
                break;
            }
        }
        assert!(
            !relay_addrs_b.is_empty(),
            "Node B must acquire at least one public /p2p-circuit reservation"
        );
        println!("Node B public relay addr(s): {:?}", relay_addrs_b);

        let (node_a, mut rx_a) = start_p2p_node(&sk_a, cfg, HashSet::new())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;

        let req_msg = sign_friend_request(
            &sk_a,
            "req-live-1",
            Some("aditya".to_string()),
            "Aditya",
            Some("Hey from Ajmer!".to_string()),
            Vec::new(),
        )
        .unwrap();
        let env = WireEnvelope::sign_new(&sk_a, WirePayload::FriendRequest(req_msg)).unwrap();
        let req_id = node_a
            .send_request(node_b.local_peer_id(), relay_addrs_b, env)
            .await
            .unwrap();

        let mut received_on_b = false;
        let mut acked_on_a = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        while tokio::time::Instant::now() < deadline && (!received_on_b || !acked_on_a) {
            tokio::select! {
                Some(evt) = rx_b.recv() => {
                    if let P2pIncomingEvent::InboundRequest { peer_id, envelope, channel } = evt {
                        if matches!(envelope.payload, WirePayload::FriendRequest(_)) {
                            println!("Node B received FriendRequest from {peer_id} over public relay!");
                            received_on_b = true;
                            let ack = WireEnvelope::sign_new(&sk_b, WirePayload::FriendRequestAck { accepted: true, reason: None }).unwrap();
                            node_b.respond(channel, ack).await.unwrap();
                        }
                    }
                }
                Some(evt) = rx_a.recv() => {
                    match evt {
                        P2pIncomingEvent::OutboundResponse { request_id, envelope, .. } if request_id == req_id => {
                            if matches!(envelope.payload, WirePayload::FriendRequestAck { accepted: true, .. }) {
                                println!("Node A received FriendRequestAck over public relay!");
                                acked_on_a = true;
                            }
                        }
                        P2pIncomingEvent::OutboundFailure { request_id, error, .. } if request_id == req_id => {
                            panic!("Outbound request over public relay failed: {error}");
                        }
                        _ => {}
                    }
                }
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
        }

        assert!(received_on_b, "Node B did not receive FriendRequest over public relay");
        assert!(acked_on_a, "Node A did not receive FriendRequestAck over public relay");

        node_a.shutdown().await;
        node_b.shutdown().await;
    }
}
