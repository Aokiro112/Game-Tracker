pub mod behaviour;
pub mod node;
pub mod protocol;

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
}
