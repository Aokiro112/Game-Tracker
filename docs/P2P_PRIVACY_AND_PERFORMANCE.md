# Cross-City P2P Networking, Privacy, Security & Performance Architecture

## 1. Cryptographic Identity & Key Protection
- Each installation generates an **Ed25519** signing key (`ugc_core::identity`) using OS CSPRNG.
- The **libp2p `PeerId`** (`12D3KooW...`) is derived deterministically from the Ed25519 public key (protobuf `PublicKey` + identity multihash), verified by unit tests against `libp2p::PeerId`.
- A deterministic **Gamer ID** (`UGC-XXXXXXXX-XXXX`) and **Collision Fingerprint** (`XXXX-XXXX`) are derived via domain-separated SHA-256 hashes of the public key.
- Private keys are stored in the OS credential store via `keyring` (`Windows Credential Manager` on Windows, `Secret Service` / `keyutils` on Linux) with an automatic encrypted local seal fallback (`ChaCha20-Poly1305`) when no Secret Service daemon is running. **Plaintext private keys are never stored in SQLite or transmitted over the network.**
- Identity migration/backup uses **Argon2id** key derivation + **ChaCha20-Poly1305** AEAD (`ugc-id-backup-v1`).

## 2. Cross-City Peer-to-Peer Connectivity Workflow (`crates/ugc-p2p`)
1. **Dormant by Default:** When `p2p.enabled = false`, zero libp2p sockets, zero swarm tasks, and zero DHT background queries run.
2. **Transports:** `SwarmBuilder` configures **QUIC** (`/udp/0/quic-v1`) and **TCP** (`/tcp/0` + **Noise** + **Yamux**) plus **DNS** and **Circuit Relay v2 client**. Ephemeral listen ports mean users never need manual router port forwarding.
3. **Bootstrap & Kademlia DHT:** Joins the DHT via configurable bootstrap nodes (`p2p.bootstrap_peers`). Bootstrap nodes are used strictly for routing/NAT checks; **gaming histories, libraries, and SQLite records are never uploaded to bootstrap peers or relays.**
4. **Username Discovery (Opt-In):** When enabled (`p2p.dht_discovery_enabled = true`), publishes an expiring, Ed25519-signed `SignedDiscoveryRecord` under `ugc:user:<username>`. Lookups verify the Ed25519 signature, PeerId binding, and expiry timestamp, and present `#XXXX-XXXX` collision fingerprints.
5. **NAT Detection & Hole Punching:** Uses **Identify** + **AutoNAT** to detect reachability (`Public` vs `Private (NAT)`), reserves slots on configured **Circuit Relay v2** nodes (`/p2p-circuit`), and runs **DCUtR** to attempt coordinated hole punching and upgrade relayed connections into direct P2P connections.
6. **Relay Fallback & Outbox Backoff:** If symmetric NAT, CGNAT, or strict firewalls block direct hole punching, traffic continues over encrypted Circuit Relay v2 (relay only forwards Noise/TLS-encrypted frames). Offline/unreachable peers trigger exponential backoff (`pending_network_messages` + `peer_sync_state`) instead of aggressive polling.

## 3. Security & Privacy Controls
- Every request/response frame on `/ugc/sync/1.0.0` is bounded to **256 KiB** (`MAX_WIRE_FRAME_BYTES`), version-checked (`PROTOCOL_VERSION = 1`), timestamp-windowed (`±15 min`), nonce-checked against `seen_message_nonces` for replay protection, rate-limited per peer (`45 msgs / 60s`), and Ed25519-signed (`ENVELOPE_DOMAIN_SEP`).
- `SharedProfileSnapshot` is strictly allowlist-filtered by `sharing_permissions` (`private`, `friends`, `selected_friends`, `specific_circles`, plus instant `revoked` flag). Local executable paths, OS usernames, installation directories, and raw SQLite rows are never included in snapshots.
- Decentralized **Gaming Circles** merge member records using signed versioned state (`merge_group_member_records`), where higher `version` wins and `'removed'`/`'left'` dominate at equal version+timestamp, requiring no permanent online group creator.

## 4. Memory & Performance Engineering
- **Tracker Loop Caching (`src-tauri/src/tracker_service.rs`):** Database `revision` atomic counter avoids re-querying `targets`, `installations`, `exclusions`, and `settings` on idle 2.5s ticks, and `snapshot()` uses a lightweight `id -> title` query instead of full library joins.
- **OS Suspend / Sleep Jump Guard:** Detects wall-clock or monotonic gaps `>45s` between ticks and clamps active accumulation so sleep/hibernate downtime is never counted.
- **On-Demand Disk Thumbnails (`ugcasset://...?thumb=1`):** Generates and caches `280x420` JPEG thumbnails in `assets/thumbs/`, reducing WebView decoded image RAM in library grids while preserving original artwork for Game Detail pages.
- **Frontend Lazy Chunks & Windowed Rendering:** Heavy views (`FriendsView`, `CirclesView`, `StatsView`, `ProfileView`, `SettingsView`, `GameDetailView`, `BacklogView`, `ActivityView`) load via `React.lazy`, and `LibraryView` / `ActivityView` render incrementally in 60-item / 40-item windows.
