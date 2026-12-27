use argon2::Argon2;
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use chrono::{DateTime, Duration, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use qrcode::render::svg;
use qrcode::QrCode;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{CoreError, CoreResult};

pub const INVITE_DOMAIN_SEP: &[u8] = b"UGC-INVITE-V1:";
pub const DISCOVERY_DOMAIN_SEP: &[u8] = b"UGC-DISCOVERY-V1:";
pub const FRIEND_REQ_DOMAIN_SEP: &[u8] = b"UGC-FRIEND-REQ-V1:";
pub const SNAPSHOT_DOMAIN_SEP: &[u8] = b"UGC-SNAPSHOT-V1:";
pub const GROUP_STATE_DOMAIN_SEP: &[u8] = b"UGC-GROUP-STATE-V1:";
pub const ACTIVITY_DOMAIN_SEP: &[u8] = b"UGC-ACTIVITY-V1:";
pub const ENVELOPE_DOMAIN_SEP: &[u8] = b"UGC-P2P-ENVELOPE-V1:";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerIdentityInfo {
    pub peer_id: String,
    pub public_key_b64: String,
    pub identity_fingerprint: String,
    pub gamer_id: String,
    pub username: Option<String>,
    pub username_discoverable: bool,
    pub key_storage_mode: String,
    pub created_at_utc: DateTime<Utc>,
    pub updated_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityBackupMeta {
    pub username: Option<String>,
    pub display_name: String,
    pub created_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EncryptedIdentityBackup {
    format: String,
    salt_b64: String,
    nonce_b64: String,
    ciphertext_b64: String,
    peer_id: String,
    gamer_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupPlaintext {
    secret_key_b64: String,
    meta: IdentityBackupMeta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendInvitePayload {
    pub version: u8,
    pub peer_id: String,
    pub public_key_b64: String,
    pub identity_fingerprint: String,
    pub gamer_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub addrs: Vec<String>,
    pub issued_at_utc: DateTime<Utc>,
    pub expires_at_utc: DateTime<Utc>,
    pub signature_b64: String,
}

/// Generate a fresh Ed25519 signing key using OS CSPRNG.
pub fn generate_signing_key() -> SigningKey {
    let mut seed = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut seed);
    SigningKey::from_bytes(&seed)
}

pub fn signing_key_from_bytes(bytes: &[u8]) -> CoreResult<SigningKey> {
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| CoreError::Validation("invalid Ed25519 secret key length".to_string()))?;
    Ok(SigningKey::from_bytes(&arr))
}

pub fn encode_public_key_b64(vk: &VerifyingKey) -> String {
    B64.encode(vk.as_bytes())
}

pub fn verifying_key_from_b64(b64: &str) -> CoreResult<VerifyingKey> {
    let bytes = B64
        .decode(b64.trim())
        .map_err(|e| CoreError::Validation(format!("invalid public key base64: {e}")))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| CoreError::Validation("invalid Ed25519 public key length".to_string()))?;
    VerifyingKey::from_bytes(&arr)
        .map_err(|e| CoreError::Validation(format!("invalid Ed25519 public key: {e}")))
}

/// Derive the exact libp2p PeerId string (`12D3KooW...`) from an Ed25519 verifying key.
/// Matches libp2p's protobuf PublicKey (type=Ed25519) + identity multihash encoding.
pub fn derive_libp2p_peer_id(verifying_key: &VerifyingKey) -> String {
    let mut raw = Vec::with_capacity(38);
    // Multihash: 0x00 = identity hash, 0x24 = 36-byte digest length
    raw.push(0x00);
    raw.push(0x24);
    // libp2p crypto.proto PublicKey { Type = Ed25519 (1), Data = 32 bytes }
    raw.push(0x08);
    raw.push(0x01);
    raw.push(0x12);
    raw.push(0x20);
    raw.extend_from_slice(verifying_key.as_bytes());
    bs58::encode(raw).into_string()
}

/// Derive short 8-char hex collision fingerprint `XXXX-XXXX` from public key.
pub fn derive_identity_fingerprint(verifying_key: &VerifyingKey) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ugc-fingerprint-v1:");
    hasher.update(verifying_key.as_bytes());
    let digest = hasher.finalize();
    format!(
        "{:02X}{:02X}-{:02X}{:02X}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

/// Derive deterministic human-friendly Gamer ID `UGC-XXXXXXXX-XXXX` from public key.
pub fn derive_gamer_id(verifying_key: &VerifyingKey) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ugc-gamer-id-v1:");
    hasher.update(verifying_key.as_bytes());
    let digest = hasher.finalize();
    format!(
        "UGC-{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}",
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5]
    )
}

pub fn normalize_username(raw: &str) -> CoreResult<String> {
    let trimmed = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    if trimmed.len() < 3 || trimmed.len() > 24 {
        return Err(CoreError::Validation(
            "username must be 3 to 24 characters".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
    {
        return Err(CoreError::Validation(
            "username may only contain a-z, 0-9, underscore, and dot".to_string(),
        ));
    }
    if trimmed.starts_with('.') || trimmed.ends_with('.') || trimmed.contains("..") {
        return Err(CoreError::Validation(
            "username cannot start, end, or repeat dots".to_string(),
        ));
    }
    Ok(trimmed)
}

pub fn sign_payload(signing_key: &SigningKey, domain_sep: &[u8], payload: &[u8]) -> String {
    let mut msg = Vec::with_capacity(domain_sep.len() + payload.len());
    msg.extend_from_slice(domain_sep);
    msg.extend_from_slice(payload);
    let sig: Signature = signing_key.sign(&msg);
    B64.encode(sig.to_bytes())
}

pub fn verify_payload_signature(
    public_key_b64: &str,
    expected_peer_id: Option<&str>,
    domain_sep: &[u8],
    payload: &[u8],
    signature_b64: &str,
) -> CoreResult<()> {
    let vk = verifying_key_from_b64(public_key_b64)?;
    if let Some(expected) = expected_peer_id {
        let derived = derive_libp2p_peer_id(&vk);
        if derived != expected {
            return Err(CoreError::Validation(
                "public key does not match claimed peer_id".to_string(),
            ));
        }
    }
    let sig_bytes = B64
        .decode(signature_b64.trim())
        .map_err(|e| CoreError::Validation(format!("invalid signature base64: {e}")))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| CoreError::Validation("invalid Ed25519 signature length".to_string()))?;
    let sig = Signature::from_bytes(&sig_arr);

    let mut msg = Vec::with_capacity(domain_sep.len() + payload.len());
    msg.extend_from_slice(domain_sep);
    msg.extend_from_slice(payload);

    vk.verify(&msg, &sig)
        .map_err(|_| CoreError::Validation("cryptographic signature verification failed".to_string()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InviteSignBody<'a> {
    version: u8,
    peer_id: &'a str,
    public_key_b64: &'a str,
    gamer_id: &'a str,
    username: &'a Option<String>,
    display_name: &'a str,
    addrs: &'a [String],
    issued_at_utc: &'a DateTime<Utc>,
    expires_at_utc: &'a DateTime<Utc>,
}

pub fn create_signed_invite(
    signing_key: &SigningKey,
    display_name: &str,
    username: Option<String>,
    addrs: Vec<String>,
    ttl_hours: i64,
) -> CoreResult<(FriendInvitePayload, String)> {
    let vk = signing_key.verifying_key();
    let peer_id = derive_libp2p_peer_id(&vk);
    let public_key_b64 = B64.encode(vk.as_bytes());
    let identity_fingerprint = derive_identity_fingerprint(&vk);
    let gamer_id = derive_gamer_id(&vk);
    let issued_at_utc = Utc::now();
    let expires_at_utc = issued_at_utc + Duration::hours(ttl_hours.clamp(1, 24 * 30));

    let body = InviteSignBody {
        version: 1,
        peer_id: &peer_id,
        public_key_b64: &public_key_b64,
        gamer_id: &gamer_id,
        username: &username,
        display_name,
        addrs: &addrs,
        issued_at_utc: &issued_at_utc,
        expires_at_utc: &expires_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    let signature_b64 = sign_payload(signing_key, INVITE_DOMAIN_SEP, &canonical);

    let payload = FriendInvitePayload {
        version: 1,
        peer_id,
        public_key_b64,
        identity_fingerprint,
        gamer_id,
        username,
        display_name: display_name.to_string(),
        addrs,
        issued_at_utc,
        expires_at_utc,
        signature_b64,
    };
    let json = serde_json::to_vec(&payload)?;
    let code = format!("ugc://invite/{}", B64_URL.encode(json));
    Ok((payload, code))
}

pub fn decode_and_verify_invite(raw_code: &str) -> CoreResult<FriendInvitePayload> {
    let encoded = raw_code
        .trim()
        .strip_prefix("ugc://invite/")
        .unwrap_or_else(|| raw_code.trim());
    if encoded.len() > 16 * 1024 {
        return Err(CoreError::Validation("invite code exceeds size limit".to_string()));
    }
    let bytes = B64_URL
        .decode(encoded)
        .map_err(|e| CoreError::Validation(format!("malformed invite encoding: {e}")))?;
    let payload: FriendInvitePayload = serde_json::from_slice(&bytes)
        .map_err(|e| CoreError::Validation(format!("malformed invite JSON: {e}")))?;

    if payload.version != 1 {
        return Err(CoreError::Validation(format!(
            "unsupported invite version {}",
            payload.version
        )));
    }
    if payload.expires_at_utc < Utc::now() {
        return Err(CoreError::Validation("invite code has expired".to_string()));
    }

    let body = InviteSignBody {
        version: payload.version,
        peer_id: &payload.peer_id,
        public_key_b64: &payload.public_key_b64,
        gamer_id: &payload.gamer_id,
        username: &payload.username,
        display_name: &payload.display_name,
        addrs: &payload.addrs,
        issued_at_utc: &payload.issued_at_utc,
        expires_at_utc: &payload.expires_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    verify_payload_signature(
        &payload.public_key_b64,
        Some(&payload.peer_id),
        INVITE_DOMAIN_SEP,
        &canonical,
        &payload.signature_b64,
    )?;

    let vk = verifying_key_from_b64(&payload.public_key_b64)?;
    if derive_gamer_id(&vk) != payload.gamer_id
        || derive_identity_fingerprint(&vk) != payload.identity_fingerprint
    {
        return Err(CoreError::Validation(
            "invite gamer_id or fingerprint does not match public key".to_string(),
        ));
    }

    Ok(payload)
}

pub fn generate_qr_svg(content: &str) -> CoreResult<String> {
    let code = QrCode::new(content.as_bytes())
        .map_err(|e| CoreError::Validation(format!("failed to generate QR code: {e}")))?;
    let svg_xml = code
        .render::<svg::Color>()
        .min_dimensions(200, 200)
        .dark_color(svg::Color("#f4f4f6"))
        .light_color(svg::Color("#131319"))
        .build();
    Ok(svg_xml)
}

pub fn export_encrypted_identity(
    signing_key: &SigningKey,
    passphrase: &str,
    meta: &IdentityBackupMeta,
) -> CoreResult<String> {
    if passphrase.chars().count() < 8 {
        return Err(CoreError::Validation(
            "backup passphrase must be at least 8 characters".to_string(),
        ));
    }
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);

    let mut derived_key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), &salt, &mut derived_key)
        .map_err(|e| CoreError::Validation(format!("key derivation failed: {e}")))?;

    let plaintext = BackupPlaintext {
        secret_key_b64: B64.encode(signing_key.to_bytes()),
        meta: meta.clone(),
    };
    let pt_bytes = serde_json::to_vec(&plaintext)?;
    let cipher = ChaCha20Poly1305::new_from_slice(&derived_key)
        .map_err(|e| CoreError::Validation(format!("cipher init failed: {e}")))?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), pt_bytes.as_slice())
        .map_err(|e| CoreError::Validation(format!("encryption failed: {e}")))?;

    let vk = signing_key.verifying_key();
    let backup = EncryptedIdentityBackup {
        format: "ugc-id-backup-v1".to_string(),
        salt_b64: B64.encode(salt),
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ciphertext),
        peer_id: derive_libp2p_peer_id(&vk),
        gamer_id: derive_gamer_id(&vk),
    };
    Ok(serde_json::to_string_pretty(&backup)?)
}

pub fn import_encrypted_identity(
    backup_json: &str,
    passphrase: &str,
) -> CoreResult<(SigningKey, IdentityBackupMeta)> {
    let backup: EncryptedIdentityBackup = serde_json::from_str(backup_json)
        .map_err(|e| CoreError::Validation(format!("invalid identity backup JSON: {e}")))?;
    if backup.format != "ugc-id-backup-v1" {
        return Err(CoreError::Validation("unsupported identity backup format".to_string()));
    }
    let salt = B64
        .decode(backup.salt_b64.trim())
        .map_err(|_| CoreError::Validation("invalid backup salt".to_string()))?;
    let nonce_bytes = B64
        .decode(backup.nonce_b64.trim())
        .map_err(|_| CoreError::Validation("invalid backup nonce".to_string()))?;
    let ciphertext = B64
        .decode(backup.ciphertext_b64.trim())
        .map_err(|_| CoreError::Validation("invalid backup ciphertext".to_string()))?;
    if nonce_bytes.len() != 12 {
        return Err(CoreError::Validation("invalid backup nonce length".to_string()));
    }

    let mut derived_key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), &salt, &mut derived_key)
        .map_err(|e| CoreError::Validation(format!("key derivation failed: {e}")))?;

    let cipher = ChaCha20Poly1305::new_from_slice(&derived_key)
        .map_err(|e| CoreError::Validation(format!("cipher init failed: {e}")))?;
    let pt_bytes = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_slice())
        .map_err(|_| {
            CoreError::Validation("incorrect passphrase or corrupted identity backup".to_string())
        })?;

    let plaintext: BackupPlaintext = serde_json::from_slice(&pt_bytes)?;
    let sk_bytes = B64
        .decode(plaintext.secret_key_b64.trim())
        .map_err(|_| CoreError::Validation("corrupted secret key in backup".to_string()))?;
    let sk = signing_key_from_bytes(&sk_bytes)?;
    Ok((sk, plaintext.meta))
}

/// Seal secret key locally using ChaCha20Poly1305 with a machine+app scoped key when OS keyring
/// daemon is absent (e.g., minimal Linux WMs without Secret Service). Never stores plaintext.
pub fn seal_secret_locally(signing_key: &SigningKey, machine_context: &[u8]) -> CoreResult<String> {
    let mut nonce_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);

    let mut hasher = Sha256::new();
    hasher.update(b"ugc-local-seal-v1:");
    hasher.update(machine_context);
    let key = hasher.finalize();

    let cipher = ChaCha20Poly1305::new_from_slice(&key)
        .map_err(|e| CoreError::Validation(format!("seal init failed: {e}")))?;
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), signing_key.to_bytes().as_slice())
        .map_err(|e| CoreError::Validation(format!("seal failed: {e}")))?;

    let mut combined = Vec::with_capacity(12 + ct.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ct);
    Ok(B64.encode(combined))
}

pub fn unseal_secret_locally(sealed_b64: &str, machine_context: &[u8]) -> CoreResult<SigningKey> {
    let combined = B64
        .decode(sealed_b64.trim())
        .map_err(|_| CoreError::Validation("invalid sealed secret".to_string()))?;
    if combined.len() <= 12 {
        return Err(CoreError::Validation("truncated sealed secret".to_string()));
    }
    let (nonce_bytes, ct) = combined.split_at(12);
    let mut hasher = Sha256::new();
    hasher.update(b"ugc-local-seal-v1:");
    hasher.update(machine_context);
    let key = hasher.finalize();

    let cipher = ChaCha20Poly1305::new_from_slice(&key)
        .map_err(|e| CoreError::Validation(format!("unseal init failed: {e}")))?;
    let pt = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ct)
        .map_err(|_| CoreError::Validation("failed to unseal local identity key".to_string()))?;
    signing_key_from_bytes(&pt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_peer_id_and_signed_invite_roundtrip() {
        let sk = generate_signing_key();
        let vk = sk.verifying_key();
        let peer_id = derive_libp2p_peer_id(&vk);
        assert!(peer_id.starts_with("12D3KooW"));

        let (payload, code) = create_signed_invite(
            &sk,
            "Mayank",
            Some("mayank7".to_string()),
            vec!["/ip4/127.0.0.1/tcp/4001".to_string()],
            24,
        )
        .unwrap();

        let decoded = decode_and_verify_invite(&code).unwrap();
        assert_eq!(decoded.peer_id, payload.peer_id);
        assert_eq!(decoded.gamer_id, payload.gamer_id);
        assert_eq!(decoded.username.as_deref(), Some("mayank7"));

        let svg = generate_qr_svg(&code).unwrap();
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn encrypted_identity_backup_and_local_seal_roundtrip() {
        let sk = generate_signing_key();
        let meta = IdentityBackupMeta {
            username: Some("aditya".to_string()),
            display_name: "Aditya".to_string(),
            created_at_utc: Utc::now(),
        };
        let exported = export_encrypted_identity(&sk, "StrongPassphrase123!", &meta).unwrap();
        assert!(import_encrypted_identity(&exported, "WrongPassphrase!").is_err());

        let (restored, restored_meta) =
            import_encrypted_identity(&exported, "StrongPassphrase123!").unwrap();
        assert_eq!(restored.to_bytes(), sk.to_bytes());
        assert_eq!(restored_meta.display_name, "Aditya");

        let sealed = seal_secret_locally(&sk, b"test-machine-ctx").unwrap();
        let unsealed = unseal_secret_locally(&sealed, b"test-machine-ctx").unwrap();
        assert_eq!(unsealed.to_bytes(), sk.to_bytes());
    }
}
