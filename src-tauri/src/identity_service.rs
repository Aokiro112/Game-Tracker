use std::path::Path;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chrono::Utc;
use ed25519_dalek::SigningKey;
use ugc_core::identity::{
    derive_gamer_id, derive_identity_fingerprint, derive_libp2p_peer_id, encode_public_key_b64,
    generate_signing_key, import_encrypted_identity, seal_secret_locally, signing_key_from_bytes,
    unseal_secret_locally, PeerIdentityInfo,
};
use ugc_core::social::MAX_AVATAR_B64_LEN;
use ugc_db::Database;

const KEYRING_SERVICE: &str = "universal-gaming-companion";

pub fn machine_seal_context(data_dir: &Path) -> Vec<u8> {
    let mut ctx = Vec::new();
    ctx.extend_from_slice(data_dir.to_string_lossy().as_bytes());
    if let Ok(host) = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")) {
        ctx.extend_from_slice(host.as_bytes());
    }
    ctx
}

fn try_store_in_keyring(peer_id: &str, secret_b64: &str) -> bool {
    let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, peer_id) else {
        return false;
    };
    if entry.set_password(secret_b64).is_err() {
        return false;
    }
    // Verify the keyring backend actually persists and reads back (e.g. headless Linux may lack a daemon).
    entry
        .get_password()
        .map(|v| v == secret_b64)
        .unwrap_or(false)
}

fn try_load_from_keyring(peer_id: &str) -> Option<SigningKey> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, peer_id).ok()?;
    let secret_b64 = entry.get_password().ok()?;
    let bytes = B64.decode(secret_b64.trim()).ok()?;
    signing_key_from_bytes(&bytes).ok()
}

pub fn ensure_or_load_identity(
    db: &Database,
    data_dir: &Path,
) -> Result<(PeerIdentityInfo, SigningKey), String> {
    let ctx = machine_seal_context(data_dir);
    if let Some((info, sealed_opt)) = db.get_peer_identity().map_err(|e| e.to_string())? {
        if info.key_storage_mode == "keyring" {
            if let Some(sk) = try_load_from_keyring(&info.peer_id) {
                return Ok((info, sk));
            }
        }
        if let Some(sealed) = sealed_opt {
            let sk = unseal_secret_locally(&sealed, &ctx).map_err(|e| e.to_string())?;
            return Ok((info, sk));
        }
        return Err(
            "Cryptographic identity key could not be unlocked from OS keyring or local seal. Import an encrypted identity backup to recover."
                .to_string(),
        );
    }

    // First-run: generate permanent Ed25519 identity.
    let sk = generate_signing_key();
    persist_new_signing_key(db, &ctx, &sk, None, false)
}

pub fn persist_new_signing_key(
    db: &Database,
    machine_ctx: &[u8],
    sk: &SigningKey,
    username: Option<String>,
    discoverable: bool,
) -> Result<(PeerIdentityInfo, SigningKey), String> {
    let vk = sk.verifying_key();
    let peer_id = derive_libp2p_peer_id(&vk);
    let public_key_b64 = encode_public_key_b64(&vk);
    let identity_fingerprint = derive_identity_fingerprint(&vk);
    let gamer_id = derive_gamer_id(&vk);
    let now = Utc::now();

    let secret_b64 = B64.encode(sk.to_bytes());
    let (key_storage_mode, sealed_secret_b64) = if try_store_in_keyring(&peer_id, &secret_b64) {
        // Also keep a machine-sealed backup copy in case keyring session is unavailable across restarts.
        let sealed = seal_secret_locally(sk, machine_ctx).ok();
        ("keyring".to_string(), sealed)
    } else {
        let sealed = seal_secret_locally(sk, machine_ctx).map_err(|e| e.to_string())?;
        ("sealed_local".to_string(), Some(sealed))
    };

    let info = PeerIdentityInfo {
        peer_id: peer_id.clone(),
        public_key_b64: public_key_b64.clone(),
        identity_fingerprint,
        gamer_id,
        username,
        username_discoverable: discoverable,
        key_storage_mode,
        created_at_utc: now,
        updated_at_utc: now,
    };
    db.save_peer_identity(&info, sealed_secret_b64.as_deref())
        .map_err(|e| e.to_string())?;
    let _ = db.register_device(&peer_id, "Primary Desktop", &peer_id, &public_key_b64);

    Ok((info, sk.clone()))
}

pub fn import_and_activate_identity_backup(
    db: &Database,
    data_dir: &Path,
    backup_json: &str,
    passphrase: &str,
) -> Result<(PeerIdentityInfo, SigningKey), String> {
    let (sk, meta) =
        import_encrypted_identity(backup_json, passphrase).map_err(|e| e.to_string())?;
    let ctx = machine_seal_context(data_dir);
    let (info, sk) = persist_new_signing_key(db, &ctx, &sk, meta.username.clone(), false)?;

    if let Ok(profile) = db.get_local_profile() {
        let _ = db.update_local_profile(ugc_db::repo::UpdateProfileInput {
            display_name: meta.display_name,
            avatar_path: profile.avatar_path,
            bio: profile.bio,
            featured_game_ids: profile.featured_game_ids,
            card_theme: profile.card_theme,
        });
    }
    Ok((info, sk))
}

/// Encode a small bounded 96x96 JPEG avatar for optional P2P sharing (never raw large files).
pub fn build_shareable_avatar_b64(avatar_path: Option<&str>) -> Option<String> {
    let path = avatar_path?;
    let img = image::open(path).ok()?;
    let thumb = img.thumbnail(96, 96);
    let mut buf = Vec::new();
    thumb
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Jpeg)
        .ok()?;
    let encoded = B64.encode(&buf);
    if encoded.len() <= MAX_AVATAR_B64_LEN {
        Some(encoded)
    } else {
        None
    }
}
