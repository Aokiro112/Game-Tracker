# Universal Gaming Companion

A lightweight, privacy-first, cross-platform desktop companion for **Windows 10/11** and **Linux (X11 & Wayland)** that unifies your games across launchers and standalone executables, automatically tracks playtime in the background, and stores everything locally in SQLite.

---

## Interface Preview

### Library: Poster Grid & Detailed Tinted Cards
![Library Poster Grid](docs/screenshots/library.png)

![Library Detailed Cards](docs/screenshots/library-cards.png)

### Statistics, Play Activity Spline, 90-Day Heatmap & Mastery Tiers
![Library Statistics](docs/screenshots/stats.png)

---

## Core Philosophy

1. **Universal:** Tracks Steam, Epic, GOG, Heroic, Lutris, emulators, Wine/Proton prefixes, and standalone executables without requiring platform accounts or ownership checks.
2. **Lightweight:** Built on **Tauri 2 + Rust + SQLite** with native OS process inspection (no Electron bloat, no background VM).
3. **Private & Offline-First:** Zero accounts, zero cloud backend, zero telemetry, zero game injection. All library data, sessions, and profiles live in a local SQLite database (`WAL` mode).
4. **Automatic:** Detects games launched outside the app, folds helper/child processes into one session, and recovers cleanly from crashes or unexpected shutdowns.

---

## Key Capabilities

### 1. Automatic Game Detection & Session Engine
- **Cross-Platform Native Adapters:**
  - **Linux:** Direct `/proc/<pid>` inspection (`stat`, `exe`, `cmdline`, `environ` for `WINEPREFIX`, `STEAM_COMPAT_DATA_PATH`, and `SteamAppId`), working across X11, Wayland, native binaries, Wine, and Proton without spawning external CLI tools.
  - **Windows:** Native Win32 APIs (`CreateToolhelp32Snapshot`, `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, `QueryFullProcessImageNameW`, `GetProcessTimes`, `GetLastInputInfo`) without requiring Administrator privileges or injecting into game processes.
- **Multi-Signal Matching & Process Tree Folding:**
  - Matches by canonical executable path, Wine/Proton command-line + prefix, executable name + install directory, or command-line argument filters (ideal for emulators).
  - Automatically ignores launcher and crash-handler processes (`steam`, `steamwebhelper`, `epicgameslauncher.exe`, `galaxyclient.exe`, `heroic`, `lutris`, `crashpad_handler`, plus custom exclusions).
  - Aggregates child and sibling processes into a single session so multi-process games never create duplicate sessions.
- **Monotonic Timing & Crash Recovery:**
  - Accumulates elapsed active/paused seconds using `std::time::Instant` while storing UTC RFC3339 timestamps.
  - Persists periodic 15-second heartbeats; on unexpected shutdown or reboot, interrupted sessions recover cleanly at `last_heartbeat_utc` without counting system downtime.
  - Supports global pause/resume, optional idle detection, manual session edits/discards, and audit-trailed playtime adjustments.

### 2. Unified Game Library & Discovery
- **Steam, Epic, GOG, Heroic & Lutris Auto-Discovery:** Parses Steam `libraryfolders.vdf` and `appmanifest_*.acf` (with Proton `compatdata` prefixes), Heroic Legendary/GOG stores, Epic `.item` manifests, GOG `goggame-*.info`, and Lutris `.yml` configs, caching local cover/hero artwork automatically.
- **Standalone Directory Scanner & Manual Registration:** Scans user-selected directories and supports manual executable registration with optional command-line argument patterns.
- **Artwork & Dominant Color Tinting:** Scans local folder artwork (`cover`, `poster`, `boxart`, `folder`, `hero`, `banner`) and Lutris caches offline, computes dominant cover colors for detailed card tinting, and offers optional opt-in online poster & metadata lookup (cached locally).
- **Organization:** Poster Grid and Detailed Card views, live running badges, search, sort (`Name`, `Most Played`, `Last Played`, `Personal Rating`), custom collections, tags, genres, completion statuses, and one-click Favourites.

### 3. Game Profiles & Backlog Planner
- Dedicated Game Profile page with hero/cover artwork management, developer/publisher/release metadata, lifetime & session metrics, 14-day activity chart, playtime goal progress bar, personal 1 to 10 ratings, notes, multi-target executable rules, and full session history.
- 5-column Backlog & Completion Planner (`Currently Playing`, `Backlog`, `Paused`, `Completed`, `Dropped`).

### 4. Verified Analytics & Activity Calendar
- All analytics are derived strictly from verified SQLite session records and manual adjustments:
  - Time-range filtering (`This week`, `This month`, `Last 30 days`, `This year`, `All time`, `Custom`).
  - Interactive curved SVG **Play Activity** spline chart.
  - **Streaks** (`Current Streak`, `Longest Streak`, start date) and **Last 90 Days** circular-dot heatmap.
  - **Mastery Tiers** (`Diamond 100h+`, `Platinum 50h to 100h`, `Gold 25h to 50h`, `Silver 10h to 25h`, `Bronze 1h to 10h`).
  - Game rankings by total playtime, average session length, and play frequency, plus deterministic XP & Level progression.

### 5. Cryptographic Identity, Decentralized Friends & Gaming Circles (v0.2.0)
- **Ed25519 Gamer Identity & Encrypted Backups:** Permanent libp2p `PeerId` (`12D3KooW...`), `Gamer ID` (`UGC-...`), collision fingerprint, OS keyring storage with `ChaCha20-Poly1305` local seal fallback, and Argon2id encrypted `.ugcid` identity backups.
- **Cross-City P2P Networking (`crates/ugc-p2p`):** Powered by `rust-libp2p` (QUIC, TCP, Noise, Yamux, Identify, AutoNAT, Circuit Relay v2, DCUtR hole punching, Kademlia DHT, mDNS). Dormant when unused and never sends gaming history to bootstrap or relay nodes.
- **Friends, Comparisons & Gaming Circles:** Add friends via signed `ugc://invite/...` links, QR codes, `@username` DHT lookup, or Peer ID; configure granular per-friend sharing permissions; compare game hours side-by-side; and create decentralized Gaming Circles with combined leaderboards and game overlap.
- **Local Gamer Card & Data Control:** Export a 1200x630 PNG gamer card offline, run in background system tray, and create hot SQLite backups or full JSON/CSV exports.

---

## Architecture & Tech Stack

| Component | Technology | Purpose |
| :--- | :--- | :--- |
| **Desktop Shell** | Tauri 2 (`tray-icon`, custom `ugcasset://` protocol) | Lightweight native WebView (`WebKitGTK` / `WebView2`) + tray |
| **Core Engine** | Rust (`crates/ugc-core`) | Domain model, identity/crypto, launcher parsers, process matcher, session coordinator |
| **P2P Layer** | Rust (`crates/ugc-p2p`) | `rust-libp2p` swarm (QUIC/TCP, Noise, Kademlia DHT, AutoNAT, Relay v2, DCUtR, mDNS) |
| **Platform Layer** | Rust (`crates/ugc-platform`) | OS-specific process & idle adapters (`linux.rs`, `windows.rs`) |
| **Persistence** | SQLite via `rusqlite` (`crates/ugc-db`) | Versioned migrations (v1 + v2 social/P2P), WAL mode, FK constraints, analytics, hot backup/restore |
| **Frontend** | React 19 + TypeScript + Tailwind CSS v4 | Dark obsidian UI, lazy-loaded views, custom SVG spline charts, HTML5 Canvas PNG exporter |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/P2P_PRIVACY_AND_PERFORMANCE.md](docs/P2P_PRIVACY_AND_PERFORMANCE.md) for the full schema and design specification.

---

## Quick Install

### Linux (One Command)
```bash
curl -fsSL https://raw.githubusercontent.com/Aokiro112/Game-Tracker/main/install.sh | bash
```
- Installs the binary to `~/.local/bin/universal-gaming-companion` and registers the desktop entry and icon in `~/.local/share/applications/`.
- If no prebuilt release exists yet (or to compile locally), pass `--from-source`:
  ```bash
  curl -fsSL https://raw.githubusercontent.com/Aokiro112/Game-Tracker/main/install.sh | bash -s -- --from-source
  ```
- To uninstall (keeps your SQLite database):
  ```bash
  curl -fsSL https://raw.githubusercontent.com/Aokiro112/Game-Tracker/main/install.sh | bash -s -- --uninstall
  ```

### Windows (One Command, PowerShell)
```powershell
irm https://raw.githubusercontent.com/Aokiro112/Game-Tracker/main/install.ps1 | iex
```
Downloads the latest NSIS installer from GitHub Releases and installs for the current user (no Administrator prompt required).

### Windows (Winget)
Once published to `microsoft/winget-pkgs` (manifests are generated automatically on each release):
```powershell
winget install Aokiro112.UniversalGamingCompanion
```

---

## Building & Running from Source

### Prerequisites
- **Rust** (stable toolchain) & **Cargo**
- **Node.js** (v20+) & **npm**
- **Linux system libraries:** `webkit2gtk-4.1`, `gtk+-3.0`, `librsvg-2.0`, `openssl`, `sqlite3`, and `libappindicator` (optional `zenity` or `kdialog` for native file dialogs)
- **Windows:** MSVC build tools + WebView2 runtime

### Install Dependencies & Run Tests
```bash
npm install
npm run build
cargo test --offline --workspace
```

### Build Standalone Desktop Binary
```bash
cargo build --release --features tauri/custom-protocol -p universal-gaming-companion
```
The compiled binary is output to `target/release/universal-gaming-companion` (or `.exe` on Windows).
