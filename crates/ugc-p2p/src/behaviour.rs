#![allow(unreachable_code)]

use libp2p::autonat;
use libp2p::dcutr;
use libp2p::identify;
use libp2p::kad;
use libp2p::mdns;
use libp2p::ping;
use libp2p::relay;
use libp2p::request_response;
use libp2p::swarm::behaviour::toggle::Toggle;
use libp2p::swarm::NetworkBehaviour;

use crate::protocol::UgcWireCodec;

#[allow(unreachable_code)]
#[derive(NetworkBehaviour)]
pub struct UgcBehaviour {
    pub relay_client: relay::client::Behaviour,
    pub dcutr: dcutr::Behaviour,
    pub autonat: autonat::Behaviour,
    pub identify: identify::Behaviour,
    pub kad: kad::Behaviour<kad::store::MemoryStore>,
    pub mdns: Toggle<mdns::tokio::Behaviour>,
    pub ping: ping::Behaviour,
    pub sync: request_response::Behaviour<UgcWireCodec>,
}
