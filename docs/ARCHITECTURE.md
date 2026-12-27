# Universal Gaming Companion: Architecture & Technical Specification

## 1. Product Understanding

**Universal Gaming Companion** is a local-first, privacy-respecting cross-platform desktop application for **Windows 10/11** and **modern Linux (X11 & Wayland)** that unifies game libraries and automatically tracks playtime across every source (Steam, Epic Games, GOG, Heroic, Lutris, emulators, Wine/Proton prefixes, and standalone executables) without requiring mandatory accounts, centralized game-history servers, administrative privileges, or game process injection.

Beyond passive playtime recording, it serves as a unified personal gaming hub:
- **Automatic Background Tracker:** Monitors running OS processes via native interfaces, distinguishes launchers and helper processes from actual games, aggregates child processes into a single session, tracks elapsed time using monotonic clocks, and recovers cleanly from crashes, sleep, or sudden power loss via periodic heartbeats.
- **Unified Library & Backlog:** Consolidates multi-source installations (including multiple installs of one game) into a single dark-minimal library with custom collections, tags, completion states, ratings, and notes.
- **Analytics & Gaming Identity:** Computes all statistics strictly from verified session history + explicit adjustments (no cached drift), powering time-series activity charts, GitHub-style 90-day/annual heatmaps, streaks, mastery tiers, and a purely local gamer profile with optional PNG card export.

---

## 2. Technology Stack Evaluation & Selection

| Layer | Candidate Options | Evaluation | Selected Choice |
| :--- | :--- | :--- | :--- |
| **Desktop Shell** | **Tauri 2**, Electron, Iced/Slint (pure Rust GUI) | **Electron** bundles Chromium + Node (~150 to 250 MB RAM idle, >100 MB installer). **Iced/Slint** are lightweight (~25 MB) but slow down rich custom data-viz, complex poster/tint grids, and responsive desktop layouts. **Tauri 2** uses the OS native WebView (`WebView2` on Windows, `WebKitGTK 4.1` on Linux) and keeps installers ~10 to 25 MB while keeping the Rust tracking engine decoupled from the UI. | **Tauri 2** |
| **Backend & System Engine** | **Rust**, Go, C++ | **Rust** provides zero-cost abstractions, safe FFI to Win32 (`windows-sys`), direct zero-allocation `/proc` parsing on Linux, deterministic memory usage without GC pauses, and easy sharing of core logic across desktop UI and tests. | **Rust (Cargo Workspace)** |
| **Database** | **rusqlite (SQLite)**, SQLx | **SQLx** adds heavy async proc-macro compile overhead and compile-time DB dependencies. **rusqlite** (`bundled` + `backup`) embeds SQLite 3 directly with WAL mode, `PRAGMA foreign_keys = ON`, synchronous transaction control via a single writer connection, and online hot backups via SQLite's native Backup API. | **rusqlite (bundled SQLite + WAL)** |
| **Frontend UI** | **React 19 + TypeScript + Vite**, Svelte 5 | Both compile to lean bundles under Tauri. **React + TypeScript** provides mature virtualized grid/list tooling, clean component composition for complex bento analytics/charts, and strong long-term maintainability. | **React + TypeScript + Vite** |
| **Styling & Charts** | **Tailwind CSS v4 + custom SVG/Canvas charts**, Recharts/Chart.js | Heavy charting libraries bloat bundle size and resist exact aesthetic control. Custom lightweight SVG spline/bar/heatmap primitives + Tailwind CSS v4 give pixel-accurate control matching the dark obsidian reference UI with minimal bundle footprint. | **Tailwind CSS v4 + Lightweight Custom SVG Charts** |

---

## 3. Proposed System Architecture

```
+-----------------------------------------------------------------------+
|                       Frontend (React + TS + Vite)                    |
|  Library (Grid/List) | Stats & Heatmap | Activity | Profile | Settings|
+-----------------------------------+-----------------------------------+
                                    | Tauri IPC (Commands + Typed Events)
+-----------------------------------v-----------------------------------+
|                        src-tauri (App Shell & Tray)                   |
|   Tauri Commands  |  System Tray (Hide/Show/Pause)  |  Event Emitter  |
+-------------------+-------------------------+-------------------------+
                    |                         |
         +----------v----------+   +----------v----------+
         |       ugc-db        |   |      ugc-core       |
         |  SQLite + WAL Mode  |   |  Session State Mach.|
         |  Embedded Migrations|<--|  Game Matcher       |
         |  Transactions       |   |  Process Tree Agg.  |
         |  Hot Backup/Export  |   |  Monotonic Clock    |
         +---------------------+   +----------+----------+
                                              | ProcessInspector Trait
                                   +----------v----------+
                                   |    ugc-platform     |
                                   | Linux (/proc)       |
                                   | Windows (Win32 API) |
                                   | Idle Hooks (Opt.)   |
                                   +---------------------+
```

---

## 4. Directory Structure

```
Tracker/
├── Cargo.toml                  # Cargo workspace definition
├── package.json                # Frontend dependencies & scripts
├── vite.config.ts              # Vite bundler config for Tauri
├── tsconfig.json
├── index.html
├── docs/
│   └── ARCHITECTURE.md         # Architecture, schema, & milestone plan
├── crates/
│   ├── ugc-core/               # Shared pure Rust domain & tracking engine
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── domain.rs       # Game, Installation, LaunchTarget, Session, Profile
│   │       ├── error.rs        # Typed domain errors
│   │       ├── matcher.rs      # Multi-signal game identification & exclusions
│   │       └── session.rs      # Monotonic session lifecycle & heartbeat logic
│   ├── ugc-db/                 # SQLite persistence & migrations
│   │   ├── Cargo.toml
│   │   ├── migrations/
│   │   │   └── 0001_initial_schema.sql
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── connection.rs   # WAL, FK enforcement, pragma setup
│   │       ├── migrations.rs   # Versioned transactional migration runner
│   │       └── repo.rs         # Games, targets, sessions, settings repositories
│   └── ugc-platform/           # Cross-platform process & idle inspection
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs          # ProcessSnapshot, ProcessInspector trait
│           ├── linux.rs        # Direct /proc/<pid> reader (exe, cmdline, stat, environ)
│           └── windows.rs      # Win32 snapshot + QueryFullProcessImageNameW
├── src-tauri/                  # Tauri 2 binary crate
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── build.rs
│   ├── capabilities/
│   │   └── default.json
│   └── src/
│       ├── lib.rs
│       ├── main.rs
│       ├── state.rs            # Shared AppState (DB handle + tracker handle)
│       └── commands.rs         # IPC command handlers
└── src/                        # React + TypeScript frontend
    ├── main.tsx
    ├── App.tsx
    ├── index.css               # Obsidian dark theme design tokens
    ├── types/
    └── components/
```

---

## 5. Cross-Platform Process Detection Strategy

### Shared Matching & Aggregation (`ugc-core`)
1. **Adaptive Polling:** Scan processes at a configurable low-overhead cadence (e.g. every `2s` to `3s` when idle, `1s` to `2s` when a game is active to detect termination promptly), with DB revision caching so idle ticks execute zero SQLite reads.
2. **Launcher & Helper Exclusion:** Match candidate processes against `process_exclusions` (e.g., `steam`, `steamwebhelper`, `epicgameslauncher`, `eosoverlayrenderer`, `galaxyclient`, `lutris`, `crashpad_handler`). Excluded processes are never treated as a game session, though their PIDs serve as parent anchors.
3. **Multi-Signal Identification Priority:**
   - **Exact Canonical Executable Path** (`GameLaunchTarget.executable_path`)
   - **Wine/Proton Command-Line + Prefix Match** (e.g., `wine64-preloader` or `pressure-vessel` running `...\Game.exe` inside a registered `wine_prefix`)
   - **Executable Filename + Install Directory Prefix** (`executable_name` inside `install_dir`)
   - **Command-Line Pattern Match** (for emulators like `retroarch -L ... game.iso` or runtime wrappers like `java -jar ...`)
4. **Process Tree Aggregation (No Duplicate Sessions):**
   - When a matched game spawns child processes (anti-cheat bootstrap, launcher stub -> real binary, crash reporters, Unreal/Unity sub-processes), `ugc-core` traverses `ppid -> pid` relationships and binds all descendants (and matching siblings sharing the same `install_dir`) to the **single open session** via `session_processes`.
   - A session remains active until **all** tracked game processes in that session group exit (plus a configurable short grace window, e.g., 5s, for launcher-relaunch handoffs where a bootstrapper exits right as the main game binary starts).
5. **Monotonic Elapsed Time & Heartbeat Recovery:**
   - Active duration is accumulated using `std::time::Instant` deltas while wall-clock `started_at_utc`, `last_heartbeat_utc`, and `ended_at_utc` are persisted in UTC RFC3339.
   - If the app or OS shuts down unexpectedly, on next startup any session still marked `active` or `paused` is closed at `last_heartbeat_utc` with status `'recovered'`, never counting computer downtime. An OS sleep/suspend jump guard also clamps wall-clock/monotonic gaps above 45s between ticks.

### Linux Strategy (`ugc-platform/src/linux.rs`)
- Reads `/proc` directly in Rust without spawning `ps` or `pgrep`:
  - `/proc/<pid>/stat` for `pid`, `ppid`, `comm`, and process start ticks (handles PID reuse!).
  - `/proc/<pid>/exe` (`readlink`) for resolved native binary path; gracefully handles `EACCES`/`ENOENT` without failing the scan.
  - `/proc/<pid>/cmdline` (NUL-delimited) to inspect Wine/Proton `.exe` arguments, Steam `AppId`, and emulator ROM arguments.
  - `/proc/<pid>/environ` (optional, own-UID only, never fails on permission error) for `WINEPREFIX`, `STEAM_COMPAT_DATA_PATH`, and `SteamAppId`.
- **Idle Detection (Optional):** Gracefully probes DBus screensaver/idle portals or X11 `XScreenSaverQueryInfo` only when enabled; degrades cleanly on Wayland compositors (e.g., Hyprland/Sway) without assuming availability.

### Windows Strategy (`ugc-platform/src/windows.rs`)
- Uses native Win32 APIs (`CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)` + `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW` + `GetProcessTimes`):
  - `PROCESS_QUERY_LIMITED_INFORMATION` works without Administrator privileges for user processes and avoids intrusive handles that trigger anti-cheat software.
  - Case-insensitive normalized path comparison (`C:\...`).
  - Optional idle detection via `GetLastInputInfo`.

---

## 6. Milestones

- **Phase 1: Foundation:** Cargo workspace (`ugc-core`, `ugc-db`, `ugc-platform`, `src-tauri`), SQLite schema + transactional migrations + unit tests, platform adapter abstraction + Linux `/proc` & Windows Win32 adapters, Tauri 2 + React + Tailwind dark obsidian UI shell wired to real SQLite IPC.
- **Phase 2: Tracking Engine:** Live background process monitor loop, multi-signal matcher, launcher/child-process aggregation, monotonic clock + heartbeat persistence, startup crash recovery, pause/resume, manual adjustments.
- **Phase 3: Game Library:** Executable picker registration, directory scanner, Steam/Epic/GOG/Heroic/Lutris auto-discovery, local artwork caching + lazy thumbnails + dominant color extraction, game detail pages, collections/tags/search/sort.
- **Phase 4: Statistics:** Verified session aggregation queries, spline Play Activity chart, 90-day GitHub-style heatmap, streaks, mastery tiers, game rankings, custom date ranges.
- **Phase 5: Personal Gaming Companion:** Local gamer profile, backlog/status workflow, ratings/notes/goals, PNG profile card generator, JSON/CSV data export.
- **Phase 6: Performance & Release:** System tray background mode, autostart, online hot SQLite backup & restore UI, Windows NSIS & Linux tarball/deb packaging.
- **Phase 7: Decentralized Identity, Friends & Gaming Circles (v0.2.0):** Ed25519 identity + OS keyring/local seal, Argon2id encrypted `.ugcid` backups, `crates/ugc-p2p` (`rust-libp2p` QUIC/TCP, Noise, Kademlia DHT, AutoNAT, Circuit Relay v2, DCUtR, mDNS), signed invites/QR, granular sharing permissions, friend stats comparison, and decentralized Gaming Circles.
