import {
  Activity,
  AlertTriangle,
  Database,
  Download,
  FolderPlus,
  Globe,
  HardDriveDownload,
  Plus,
  RotateCcw,
  Shield,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import type {
  AppResourceUsage,
  P2pNetworkStatus,
  PlatformCapabilities,
  ProcessExclusion,
  ProcessProbeResult,
  SharingPermission,
  SharingVisibility,
} from "../types/companion";
import {
  addProcessExclusion,
  createDatabaseBackup,
  exportLibraryData,
  getAppResourceUsage,
  getSocialBootstrap,
  pickNativePath,
  probeRunningProcesses,
  removeProcessExclusion,
  restoreDatabaseBackup,
  setP2pEnabled,
  upsertSharingPermission,
} from "../lib/api";

interface SettingsViewProps {
  dbPath: string;
  platform: PlatformCapabilities;
  settings: Record<string, string>;
  exclusions: ProcessExclusion[];
  onToggleSetting: (key: string, value: string) => Promise<void>;
  onReload: () => Promise<void>;
}

export function SettingsView({
  dbPath,
  platform,
  settings,
  exclusions,
  onToggleSetting,
  onReload,
}: SettingsViewProps) {
  const [probe, setProbe] = useState<ProcessProbeResult | null>(null);
  const [usage, setUsage] = useState<AppResourceUsage | null>(null);
  const [p2pStatus, setP2pStatus] = useState<P2pNetworkStatus | null>(null);
  const [globalPerm, setGlobalPerm] = useState<SharingPermission | null>(null);
  const [relayInput, setRelayInput] = useState("");
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void getAppResourceUsage().then(setUsage).catch(() => undefined);
    void getSocialBootstrap()
      .then((s) => {
        setP2pStatus(s.p2pStatus);
        const gp = s.permissions.find(
          (p) => p.scopeType === "global" && p.targetId === "default"
        );
        if (gp) setGlobalPerm(gp);
      })
      .catch(() => undefined);
  }, []);

  // Add exclusion form
  const [exclPattern, setExclPattern] = useState("");
  const [exclType, setExclType] = useState("executable_name");

  // Restore confirmation dialog
  const [pendingRestorePath, setPendingRestorePath] = useState<string | null>(
    null
  );

  const relayPeers: string[] = (() => {
    try {
      const parsed = JSON.parse(settings["p2p.relay_peers"] || "[]");
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  })();

  async function handleAddRelay(e: React.FormEvent) {
    e.preventDefault();
    const addr = relayInput.trim();
    if (!addr) return;
    if (!relayPeers.includes(addr)) {
      await onToggleSetting(
        "p2p.relay_peers",
        JSON.stringify([...relayPeers, addr])
      );
    }
    setRelayInput("");
  }

  const scanDirs: string[] = (() => {
    try {
      const parsed = JSON.parse(settings["library.scan_directories"] || "[]");
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  })();

  async function handleProbe() {
    try {
      setBusy(true);
      const result = await probeRunningProcesses();
      setProbe(result);
    } finally {
      setBusy(false);
    }
  }

  async function handleBackup() {
    try {
      setBusy(true);
      const dest = await createDatabaseBackup();
      setStatusMessage(`Hot SQLite backup saved to: ${dest}`);
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handlePickRestore() {
    try {
      const picked = await pickNativePath("database");
      if (picked) {
        setPendingRestorePath(picked);
      }
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleConfirmRestore() {
    if (!pendingRestorePath) return;
    try {
      setBusy(true);
      await restoreDatabaseBackup(pendingRestorePath);
      setPendingRestorePath(null);
      await onReload();
      setStatusMessage("Database restored and verified successfully.");
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleExport(format: "json" | "csv") {
    try {
      setBusy(true);
      const dest = await exportLibraryData(format);
      setStatusMessage(`Exported ${format.toUpperCase()} to: ${dest}`);
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleAddScanDir() {
    try {
      const dir = await pickNativePath("directory");
      if (!dir) return;
      if (!scanDirs.includes(dir)) {
        const next = [...scanDirs, dir];
        await onToggleSetting("library.scan_directories", JSON.stringify(next));
      }
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleRemoveScanDir(dir: string) {
    const next = scanDirs.filter((d) => d !== dir);
    await onToggleSetting("library.scan_directories", JSON.stringify(next));
  }

  async function handleAddExclusion(e: React.FormEvent) {
    e.preventDefault();
    if (!exclPattern.trim()) return;
    await addProcessExclusion(exclPattern.trim(), exclType, "User exclusion");
    setExclPattern("");
    await onReload();
  }

  const toggleItems = [
    {
      key: "tracking.enabled",
      label: "Automatic Game Detection",
      desc: "Continuously monitor OS processes via native interfaces in the background.",
    },
    {
      key: "tracking.idle_detection_enabled",
      label: "Idle Detection (Optional)",
      desc: platform.idleDetectionSupported
        ? "Pause active playtime after inactivity timeout."
        : "Not uniformly exposed on current display server (e.g. Wayland); safely disabled by default.",
    },
    {
      key: "window.close_to_tray",
      label: "Close Window to System Tray",
      desc: "Keep background tracking running quietly when closing the main window.",
    },
    {
      key: "system.autostart",
      label: "Launch on System Startup",
      desc: "Start Universal Gaming Companion minimized on login.",
    },
    {
      key: "privacy.online_metadata_enabled",
      label: "Optional Online Metadata Retrieval",
      desc: "Disabled by default. Core tracking, analytics, and library work 100% offline.",
    },
  ];

  return (
    <div className="h-full overflow-y-auto p-6">
      <h1 className="text-xl font-semibold tracking-tight text-white">
        Settings & Data Control
      </h1>
      <p className="mt-1 text-xs text-[#7c7c8a]">
        Local-first privacy controls, scan folders, process rules, backups, and
        exports.
      </p>

      {statusMessage && (
        <div className="mt-4 break-all rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-300">
          {statusMessage}
        </div>
      )}

      <div className="mt-5 grid grid-cols-1 gap-4 lg:grid-cols-2">
        {/* Privacy & Tracking Preferences */}
        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <div className="flex items-center gap-2 text-sm font-medium text-white">
            <Shield className="h-4 w-4 text-[#e11d74]" />
            Tracking & System Behavior
          </div>

          <div className="mt-4 space-y-4">
            {toggleItems.map((item) => {
              const enabled = settings[item.key] === "true";
              return (
                <div
                  key={item.key}
                  className="flex items-start justify-between gap-4"
                >
                  <div>
                    <div className="text-xs font-medium text-white">
                      {item.label}
                    </div>
                    <div className="mt-0.5 text-[11px] leading-relaxed text-[#7c7c8a]">
                      {item.desc}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      void onToggleSetting(item.key, enabled ? "false" : "true")
                    }
                    className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${
                      enabled ? "bg-[#e11d74]" : "bg-white/10"
                    }`}
                  >
                    <span
                      className={`block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                        enabled ? "translate-x-4" : "translate-x-1"
                      }`}
                    />
                  </button>
                </div>
              );
            })}

            <div className="flex items-center justify-between border-t border-white/[0.06] pt-3 text-xs">
              <span className="text-[#a1a1aa]">Idle Timeout (seconds)</span>
              <input
                type="number"
                min={30}
                max={3600}
                value={settings["tracking.idle_timeout_seconds"] ?? "300"}
                onChange={(e) =>
                  void onToggleSetting(
                    "tracking.idle_timeout_seconds",
                    e.target.value
                  )
                }
                className="w-24 rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1 text-right text-xs text-white"
              />
            </div>
          </div>
        </div>

        {/* Native Process Adapter & Backup/Export */}
        <div className="space-y-4">
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-sm font-medium text-white">
                <Activity className="h-4 w-4 text-emerald-400" />
                Native Process Adapter ({platform.os} · {platform.displayServer}
                )
              </div>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleProbe()}
                className="rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#22222c] disabled:opacity-50"
              >
                Probe OS Processes
              </button>
            </div>
            {platform.notes && (
              <p className="mt-2 text-[11px] text-[#7c7c8a]">{platform.notes}</p>
            )}
            {probe && (
              <div className="mt-3 rounded-lg border border-white/[0.06] bg-[#0e0e13] p-3 text-xs">
                <div className="font-medium text-emerald-400">
                  Detected {probe.processCount} running OS processes
                </div>
                <div className="mt-1 truncate text-[11px] text-[#8e8e9c]">
                  Sample: {probe.sampleNames.join(", ")}
                </div>
              </div>
            )}

            {usage && (
              <div className="mt-3 flex items-center justify-between rounded-lg border border-white/[0.06] bg-[#0e0e13] px-3 py-2.5 text-xs">
                <div>
                  <div className="font-medium text-white">
                    App Memory (PSS): {usage.totalPssMb} MB
                  </div>
                  <div className="text-[11px] text-[#7c7c8a]">
                    Rust Core: {usage.mainPssMb} MB · WebView ({usage.childProcessCount} proc): {usage.webviewPssMb} MB
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => void getAppResourceUsage().then(setUsage)}
                  className="rounded border border-white/10 px-2 py-1 text-[11px] text-[#a1a1aa] hover:text-white"
                >
                  Refresh
                </button>
              </div>
            )}
          </div>

          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-sm font-medium text-white">
                <Database className="h-4 w-4 text-[#f472b6]" />
                SQLite Database, Backup & Export
              </div>
            </div>
            <div className="mt-2.5 break-all rounded-lg bg-[#0e0e13] px-3 py-2 font-mono text-[11px] text-[#9a9aa6]">
              {dbPath}
            </div>
            <div className="mt-3 flex flex-wrap gap-2">
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleBackup()}
                className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#22222c]"
              >
                <HardDriveDownload className="h-3.5 w-3.5" />
                Hot Backup
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handlePickRestore()}
                className="flex items-center gap-1.5 rounded-lg border border-amber-500/25 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-200 hover:bg-amber-500/20"
              >
                <RotateCcw className="h-3.5 w-3.5" />
                Restore DB
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleExport("json")}
                className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#22222c]"
              >
                <Download className="h-3.5 w-3.5" />
                Export JSON
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleExport("csv")}
                className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#22222c]"
              >
                <Download className="h-3.5 w-3.5" />
                Export Sessions CSV
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Decentralized P2P Networking & Global Sharing Privacy */}
      <div className="mt-4 grid grid-cols-1 gap-4 lg:grid-cols-2">
        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-sm font-medium text-white">
              <Globe className="h-4 w-4 text-sky-400" />
              Cross-City P2P Networking
            </div>
            <button
              type="button"
              onClick={() =>
                void setP2pEnabled(!(settings["p2p.enabled"] === "true")).then(
                  async (st) => {
                    setP2pStatus(st);
                    await onReload();
                  }
                )
              }
              className={`rounded-lg px-3 py-1 text-xs font-medium ${
                settings["p2p.enabled"] === "true"
                  ? "bg-emerald-500/20 text-emerald-300"
                  : "bg-white/10 text-white"
              }`}
            >
              {settings["p2p.enabled"] === "true" ? "Enabled" : "Dormant"}
            </button>
          </div>
          <p className="mt-1.5 text-[11px] leading-relaxed text-[#7c7c8a]">
            Uses libp2p (QUIC/TCP, Noise, AutoNAT, Circuit Relay v2, DCUtR hole
            punching, Kademlia DHT, mDNS). Bootstrap & relay nodes only assist
            connectivity and never receive gaming history.
          </p>

          {p2pStatus && (
            <div className="mt-3 rounded-lg border border-white/[0.06] bg-[#0e0e13] p-3 text-[11px] text-[#b4b4c0]">
              <div>
                State:{" "}
                <span className="text-white">
                  {p2pStatus.running ? "Running" : "Dormant"}
                </span>{" "}
                · NAT: <span className="text-white">{p2pStatus.natStatus}</span>{" "}
                · DHT Peers:{" "}
                <span className="text-white">{p2pStatus.dhtRoutingPeers}</span>
              </div>
              {p2pStatus.relayReservations.length > 0 && (
                <div className="mt-1 truncate text-sky-300">
                  Relay circuit: {p2pStatus.relayReservations[0]}
                </div>
              )}
            </div>
          )}

          <div className="mt-3 space-y-2.5 text-xs">
            {[
              [
                "p2p.mdns_enabled",
                "Local Network Discovery (mDNS)",
                "Automatically discover friends on the same LAN.",
              ],
              [
                "p2p.activity_sharing_enabled",
                "Share Activity Feed Events",
                "Allow approved friends to see game start/completion events.",
              ],
            ].map(([key, lbl, desc]) => {
              const on = settings[key] === "true";
              return (
                <div key={key} className="flex items-start justify-between gap-3">
                  <div>
                    <div className="font-medium text-white">{lbl}</div>
                    <div className="text-[11px] text-[#7c7c8a]">{desc}</div>
                  </div>
                  <button
                    type="button"
                    onClick={() => void onToggleSetting(key, on ? "false" : "true")}
                    className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${
                      on ? "bg-[#e11d74]" : "bg-white/10"
                    }`}
                  >
                    <span
                      className={`block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                        on ? "translate-x-4" : "translate-x-1"
                      }`}
                    />
                  </button>
                </div>
              );
            })}
          </div>

          <form onSubmit={handleAddRelay} className="mt-3 flex gap-2">
            <input
              value={relayInput}
              onChange={(e) => setRelayInput(e.target.value)}
              placeholder="Custom Circuit Relay v2 multiaddr (/ip4/.../p2p/...)"
              className="flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1.5 font-mono text-[11px] text-white outline-none"
            />
            <button
              type="submit"
              className="rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs text-white"
            >
              Add Relay
            </button>
          </form>
          {relayPeers.length > 0 && (
            <div className="mt-2 space-y-1">
              {relayPeers.map((rp) => (
                <div
                  key={rp}
                  className="flex items-center justify-between rounded bg-[#0e0e13] px-2.5 py-1 font-mono text-[10px] text-[#9a9aa6]"
                >
                  <span className="truncate">{rp}</span>
                  <button
                    type="button"
                    onClick={() =>
                      void onToggleSetting(
                        "p2p.relay_peers",
                        JSON.stringify(relayPeers.filter((x) => x !== rp))
                      )
                    }
                    className="text-rose-400"
                  >
                    Remove
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>

        {globalPerm && (
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-sm font-medium text-white">
                <Shield className="h-4 w-4 text-[#f472b6]" />
                Default Friend Sharing Privacy
              </div>
              <select
                value={globalPerm.visibility}
                onChange={(e) =>
                  setGlobalPerm({
                    ...globalPerm,
                    visibility: e.target.value as SharingVisibility,
                  })
                }
                className="rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1 text-xs text-white"
              >
                <option value="friends">Friends</option>
                <option value="selected_friends">Selected Friends</option>
                <option value="specific_circles">Specific Circles</option>
                <option value="private">Private (Share Nothing)</option>
              </select>
            </div>
            <p className="mt-1 text-[11px] text-[#7c7c8a]">
              Local executable paths, OS usernames, and raw SQLite rows are
              never exposed.
            </p>
            <div className="mt-3 grid grid-cols-2 gap-2 text-[11px]">
              {(
                [
                  ["shareDisplayName", "Display Name"],
                  ["shareAvatar", "Avatar"],
                  ["shareBio", "Bio"],
                  ["shareTotalPlaytime", "Total Playtime"],
                  ["shareGamesPlayed", "Games Played"],
                  ["shareFavoriteGames", "Favourite Games"],
                  ["shareMostPlayed", "Most Played"],
                  ["shareCompletedGames", "Completed Games"],
                  ["shareIndividualGamePlaytime", "Per-Game Playtime"],
                  ["shareCurrentlyPlaying", "Currently Playing"],
                  ["shareGamingActivity", "Gaming Activity"],
                  ["shareMilestones", "Milestones & Streaks"],
                ] as const
              ).map(([field, lbl]) => (
                <label
                  key={field}
                  className="flex cursor-pointer items-center gap-2 rounded border border-white/[0.05] bg-[#0e0e13] px-2.5 py-1.5 text-[#d4d4dc]"
                >
                  <input
                    type="checkbox"
                    checked={globalPerm[field]}
                    onChange={(e) =>
                      setGlobalPerm({ ...globalPerm, [field]: e.target.checked })
                    }
                  />
                  {lbl}
                </label>
              ))}
            </div>
            <div className="mt-3 flex justify-end">
              <button
                type="button"
                onClick={() =>
                  void upsertSharingPermission(globalPerm).then(() =>
                    setStatusMessage("Global sharing defaults updated.")
                  )
                }
                className="rounded-lg bg-[#e11d74] px-3.5 py-1.5 text-xs font-medium text-white"
              >
                Save Sharing Defaults
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Library Scan Directories */}
      <div className="mt-4 rounded-xl border border-white/[0.07] bg-[#131319] p-5">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-sm font-medium text-white">
              Standalone Game Scan Directories ({scanDirs.length})
            </h2>
            <p className="mt-0.5 text-[11px] text-[#7c7c8a]">
              Sync Library checks Steam automatically plus any custom folders
              listed below.
            </p>
          </div>
          <button
            type="button"
            onClick={() => void handleAddScanDir()}
            className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#22222c]"
          >
            <FolderPlus className="h-3.5 w-3.5" />
            Add Folder
          </button>
        </div>
        {scanDirs.length > 0 && (
          <div className="mt-3 space-y-2">
            {scanDirs.map((dir) => (
              <div
                key={dir}
                className="flex items-center justify-between rounded-lg border border-white/[0.06] bg-[#0e0e13] px-3 py-2 font-mono text-xs text-[#d4d4dc]"
              >
                <span className="truncate">{dir}</span>
                <button
                  type="button"
                  onClick={() => void handleRemoveScanDir(dir)}
                  className="text-[#6e6e7c] hover:text-rose-400"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Process Exclusions */}
      <div className="mt-4 rounded-xl border border-white/[0.07] bg-[#131319] p-5">
        <h2 className="text-sm font-medium text-white">
          Process Exclusions ({exclusions.length})
        </h2>
        <p className="mt-0.5 text-[11px] text-[#7c7c8a]">
          Launcher and helper processes excluded from playtime tracking.
        </p>

        <form
          onSubmit={handleAddExclusion}
          className="mt-3 flex flex-wrap gap-2"
        >
          <input
            value={exclPattern}
            onChange={(e) => setExclPattern(e.target.value)}
            placeholder="e.g. battle.net.exe or /opt/launchers/"
            className="min-w-[220px] flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-1.5 font-mono text-xs text-white outline-none focus:border-[#e11d74]"
          />
          <select
            value={exclType}
            onChange={(e) => setExclType(e.target.value)}
            className="rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1.5 text-xs text-white"
          >
            <option value="executable_name">Executable Name</option>
            <option value="path_prefix">Path Prefix</option>
            <option value="cmdline_contains">Cmdline Contains</option>
          </select>
          <button
            type="submit"
            className="flex items-center gap-1 rounded-lg bg-[#e11d74] px-3 py-1.5 text-xs font-medium text-white"
          >
            <Plus className="h-3.5 w-3.5" />
            Exclude
          </button>
        </form>

        <div className="mt-3 flex flex-wrap gap-2">
          {exclusions.map((ex) => (
            <span
              key={ex.id}
              title={ex.reason ?? undefined}
              className="inline-flex items-center gap-1.5 rounded-md border border-white/[0.07] bg-[#101015] px-2.5 py-1 font-mono text-[11px] text-[#b4b4c0]"
            >
              {ex.pattern}
              {!ex.isSystemDefault && (
                <button
                  type="button"
                  onClick={() =>
                    void removeProcessExclusion(ex.id).then(onReload)
                  }
                  className="text-[#6e6e7c] hover:text-rose-400"
                >
                  ×
                </button>
              )}
            </span>
          ))}
        </div>
      </div>

      {/* Destructive Restore Confirmation Modal */}
      {pendingRestorePath && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
          <div className="w-full max-w-md rounded-xl border border-amber-500/30 bg-[#14141a] p-5">
            <div className="flex items-center gap-2 text-sm font-semibold text-amber-300">
              <AlertTriangle className="h-4 w-4" />
              Confirm Database Restore
            </div>
            <p className="mt-2 text-xs leading-relaxed text-[#b4b4c0]">
              Restoring from{" "}
              <span className="font-mono text-white">{pendingRestorePath}</span>{" "}
              will replace your current library and session history. Consider
              taking a Hot Backup first.
            </p>
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setPendingRestorePath(null)}
                className="rounded-lg border border-white/10 px-3.5 py-1.5 text-xs text-[#b4b4c0]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleConfirmRestore()}
                className="rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-black"
              >
                Restore Now
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
