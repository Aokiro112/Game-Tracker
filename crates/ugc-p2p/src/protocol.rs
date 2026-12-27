use std::io;

use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use ed25519_dalek::SigningKey;
use futures::prelude::*;
use libp2p::request_response;
use libp2p::StreamProtocol;
use serde::{Deserialize, Serialize};
use ugc_core::identity::{
    derive_libp2p_peer_id, sign_payload, verify_payload_signature, ENVELOPE_DOMAIN_SEP,
};
use ugc_core::social::{
    SharedProfileSnapshot, SignedDiscoveryRecord, SignedFriendRequestMsg, SignedGroupState,
};
use uuid::Uuid;

pub const UGC_SYNC_PROTOCOL: &str = "/ugc/sync/1.0.0";
pub const PROTOCOL_VERSION: u16 = 1;
/// Hard cap on wire message size (256 KiB) to prevent memory exhaustion / DoS.
pub const MAX_WIRE_FRAME_BYTES: usize = 256 * 1024;
/// Reject envelopes whose timestamp is older than 15 minutes or >2 minutes ahead.
pub const MAX_ENVELOPE_SKEW_SECS: i64 = 15 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum WirePayload {
    PingStatus,
    PongStatus {
        display_name: String,
        currently_playing_title: Option<String>,
        snapshot_version: i64,
    },
    DiscoveryQuery,
    DiscoveryResponse(Option<SignedDiscoveryRecord>),
    FriendRequest(SignedFriendRequestMsg),
    FriendRequestAck {
        accepted: bool,
        reason: Option<String>,
    },
    FriendAccept {
        request_id: String,
        snapshot: SharedProfileSnapshot,
    },
    FriendAcceptAck {
        ok: bool,
    },
    SyncRequest {
        since_snapshot_version: i64,
    },
    SyncResponse {
        snapshot: Option<SharedProfileSnapshot>,
        up_to_date: bool,
        revoked: bool,
    },
    PushSnapshot(SharedProfileSnapshot),
    GroupStateSync(SignedGroupState),
    GroupStateAck {
        merged_version: i64,
    },
    RevokeAccess,
    Ack {
        ok: bool,
        note: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireEnvelope {
    pub protocol_version: u16,
    pub message_id: String,
    pub nonce: String,
    pub sent_at_utc: DateTime<Utc>,
    pub sender_peer_id: String,
    pub sender_public_key_b64: String,
    pub payload: WirePayload,
    pub signature_b64: String,
}

impl WireEnvelope {
    pub fn sign_new(signing_key: &SigningKey, payload: WirePayload) -> Result<Self, String> {
        let vk = signing_key.verifying_key();
        let sender_peer_id = derive_libp2p_peer_id(&vk);
        let sender_public_key_b64 = B64.encode(vk.as_bytes());
        let message_id = Uuid::new_v4().to_string();
        let nonce = Uuid::new_v4().to_string();
        let sent_at_utc = Utc::now();

        let canonical = canonical_envelope_bytes(
            PROTOCOL_VERSION,
            &message_id,
            &nonce,
            &sent_at_utc,
            &sender_peer_id,
            &sender_public_key_b64,
            &payload,
        )?;
        let signature_b64 = sign_payload(signing_key, ENVELOPE_DOMAIN_SEP, &canonical);

        Ok(Self {
            protocol_version: PROTOCOL_VERSION,
            message_id,
            nonce,
            sent_at_utc,
            sender_peer_id,
            sender_public_key_b64,
            payload,
            signature_b64,
        })
    }

    pub fn verify(&self, authenticated_remote_peer_id: Option<&str>) -> Result<(), String> {
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(format!(
                "unsupported protocol version {}",
                self.protocol_version
            ));
        }
        if let Some(remote) = authenticated_remote_peer_id {
            if remote != self.sender_peer_id {
                return Err("envelope sender_peer_id does not match authenticated PeerId".to_string());
            }
        }
        let now = Utc::now();
        if self.sent_at_utc < now - Duration::seconds(MAX_ENVELOPE_SKEW_SECS)
            || self.sent_at_utc > now + Duration::seconds(120)
        {
            return Err("envelope timestamp outside replay protection window".to_string());
        }
        let canonical = canonical_envelope_bytes(
            self.protocol_version,
            &self.message_id,
            &self.nonce,
            &self.sent_at_utc,
            &self.sender_peer_id,
            &self.sender_public_key_b64,
            &self.payload,
        )?;
        verify_payload_signature(
            &self.sender_public_key_b64,
            Some(&self.sender_peer_id),
            ENVELOPE_DOMAIN_SEP,
            &canonical,
            &self.signature_b64,
        )
        .map_err(|e| e.to_string())
    }
}

fn canonical_envelope_bytes(
    protocol_version: u16,
    message_id: &str,
    nonce: &str,
    sent_at_utc: &DateTime<Utc>,
    sender_peer_id: &str,
    sender_public_key_b64: &str,
    payload: &WirePayload,
) -> Result<Vec<u8>, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        protocol_version: u16,
        message_id: &'a str,
        nonce: &'a str,
        sent_at_utc: &'a DateTime<Utc>,
        sender_peer_id: &'a str,
        sender_public_key_b64: &'a str,
        payload: &'a WirePayload,
    }
    let body = Body {
        protocol_version,
        message_id,
        nonce,
        sent_at_utc,
        sender_peer_id,
        sender_public_key_b64,
        payload,
    };
    serde_json::to_vec(&body).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Default)]
pub struct UgcWireCodec;

impl UgcWireCodec {
    pub fn protocol() -> StreamProtocol {
        StreamProtocol::new(UGC_SYNC_PROTOCOL)
    }
}

#[async_trait]
impl request_response::Codec for UgcWireCodec {
    type Protocol = StreamProtocol;
    type Request = WireEnvelope;
    type Response = WireEnvelope;

    async fn read_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Self::Request>
    where
        T: AsyncRead + Unpin + Send,
    {
        read_bounded_json(io).await
    }

    async fn read_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Self::Response>
    where
        T: AsyncRead + Unpin + Send,
    {
        read_bounded_json(io).await
    }

    async fn write_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        req: Self::Request,
    ) -> io::Result<()>
    where
        T: AsyncWrite + Unpin + Send,
    {
        write_bounded_json(io, &req).await
    }

    async fn write_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        res: Self::Response,
    ) -> io::Result<()>
    where
        T: AsyncWrite + Unpin + Send,
    {
        write_bounded_json(io, &res).await
    }
}

async fn read_bounded_json<T, M>(io: &mut T) -> io::Result<M>
where
    T: AsyncRead + Unpin + Send,
    M: for<'de> Deserialize<'de>,
{
    let mut len_buf = [0u8; 4];
    io.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_WIRE_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("wire frame size {len} exceeds bounds"),
        ));
    }
    let mut buf = vec![0u8; len];
    io.read_exact(&mut buf).await?;
    serde_json::from_slice(&buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

async fn write_bounded_json<T, M>(io: &mut T, msg: &M) -> io::Result<()>
where
    T: AsyncWrite + Unpin + Send,
    M: Serialize,
{
    let bytes =
        serde_json::to_vec(msg).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if bytes.len() > MAX_WIRE_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "outbound wire frame exceeds maximum bounds",
        ));
    }
    let len_buf = (bytes.len() as u32).to_be_bytes();
    io.write_all(&len_buf).await?;
    io.write_all(&bytes).await?;
    io.flush().await
}
