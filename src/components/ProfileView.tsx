import {
  Copy,
  Download,
  ImagePlus,
  KeyRound,
  Save,
  ShieldCheck,
  Trash2,
  Upload,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type {
  FriendDeviceRecord,
  GameLibraryEntry,
  LibrarySummaryStats,
  LocalProfile,
  PeerIdentityInfo,
} from "../types/companion";
import {
  assetUrl,
  exportEncryptedIdentityBackup,
  formatDuration,
  getSocialBootstrap,
  importEncryptedIdentityBackup,
  pickNativePath,
  revokeIdentityDevice,
  setPeerUsername,
  setProfileAvatar,
  updateLocalProfile,
} from "../lib/api";

interface ProfileViewProps {
  profile: LocalProfile;
  summary: LibrarySummaryStats;
  games: GameLibraryEntry[];
  level: number;
  xpTotal: number;
  onUpdated: () => Promise<void>;
}

export function ProfileView({
  profile,
  summary,
  games,
  level,
  xpTotal,
  onUpdated,
}: ProfileViewProps) {
  const [displayName, setDisplayName] = useState(profile.displayName);
  const [bio, setBio] = useState(profile.bio ?? "");
  const [avatarPath, setAvatarPath] = useState<string | null>(
    profile.avatarPath
  );
  const [cardTheme, setCardTheme] = useState(profile.cardTheme || "obsidian");
  const [featuredIds, setFeaturedIds] = useState<string[]>(
    profile.featuredGameIds
  );
  const [saving, setSaving] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [peerIdentity, setPeerIdentity] = useState<PeerIdentityInfo | null>(
    null
  );
  const [devices, setDevices] = useState<FriendDeviceRecord[]>([]);
  const [usernameInput, setUsernameInput] = useState("");
  const [discoverable, setDiscoverable] = useState(false);
  const [backupPassphrase, setBackupPassphrase] = useState("");
  const [importBackupText, setImportBackupText] = useState("");
  const [importPassphrase, setImportPassphrase] = useState("");

  const loadIdentity = useCallback(async () => {
    try {
      const social = await getSocialBootstrap();
      setPeerIdentity(social.identity);
      setDevices(social.devices);
      setUsernameInput(social.identity.username ?? "");
      setDiscoverable(social.identity.usernameDiscoverable);
    } catch {
      // ignore if social backend not yet ready
    }
  }, []);

  useEffect(() => {
    void loadIdentity();
  }, [loadIdentity]);

  useEffect(() => {
    setAvatarPath(profile.avatarPath);
  }, [profile.avatarPath]);

  const featuredGames =
    featuredIds.length > 0
      ? games.filter((g) => featuredIds.includes(g.id)).slice(0, 3)
      : [...games]
          .sort((a, b) => b.totalPlaytimeSeconds - a.totalPlaytimeSeconds)
          .slice(0, 3);

  async function handleSave(e: React.FormEvent) {
    e.preventDefault();
    setSaving(true);
    setStatusMsg(null);
    try {
      await updateLocalProfile({
        displayName,
        avatarPath,
        bio: bio.trim() || null,
        featuredGameIds: featuredIds,
        cardTheme,
      });
      await onUpdated();
      setStatusMsg("Local profile saved.");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  function exportProfileCardPng() {
    const canvas = document.createElement("canvas");
    canvas.width = 1200;
    canvas.height = 630;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const accents: Record<string, string> = {
      obsidian: "#e11d74",
      crimson: "#ef4444",
      emerald: "#10b981",
      slate: "#38bdf8",
    };
    const accent = accents[cardTheme] ?? "#e11d74";

    // Background
    ctx.fillStyle = "#0b0b0f";
    ctx.fillRect(0, 0, 1200, 630);

    const grad = ctx.createRadialGradient(220, 120, 20, 220, 120, 680);
    grad.addColorStop(0, `${accent}33`);
    grad.addColorStop(1, "transparent");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, 1200, 630);

    // Outer card frame
    ctx.strokeStyle = "rgba(255,255,255,0.12)";
    ctx.lineWidth = 2;
    ctx.strokeRect(36, 36, 1128, 558);

    // Header badge
    ctx.fillStyle = accent;
    ctx.fillRect(72, 76, 8, 56);

    ctx.fillStyle = "#ffffff";
    ctx.font = "bold 42px Inter, sans-serif";
    ctx.fillText(displayName || "Player", 98, 112);

    ctx.fillStyle = "#9a9aa6";
    ctx.font = "20px Inter, sans-serif";
    ctx.fillText(
      `Level ${level} · ${xpTotal.toLocaleString()} XP · Local Gamer Identity`,
      98,
      146
    );

    if (bio.trim()) {
      ctx.fillStyle = "#c4c4d0";
      ctx.font = "22px Inter, sans-serif";
      ctx.fillText(bio.trim().slice(0, 78), 72, 206);
    }

    // 4 Stat boxes
    const stats = [
      ["TOTAL HOURS", formatDuration(summary.totalPlaytimeSeconds)],
      ["GAMES PLAYED", String(summary.totalGamesPlayed)],
      ["COMPLETED", String(summary.totalCompletedGames)],
      ["SESSIONS", String(summary.totalSessions)],
    ];

    stats.forEach(([label, val], idx) => {
      const x = 72 + idx * 270;
      const y = 256;
      ctx.fillStyle = "#14141a";
      ctx.fillRect(x, y, 246, 122);
      ctx.strokeStyle = "rgba(255,255,255,0.08)";
      ctx.strokeRect(x, y, 246, 122);

      ctx.fillStyle = "#ffffff";
      ctx.font = "bold 34px Inter, sans-serif";
      ctx.fillText(val, x + 22, y + 60);

      ctx.fillStyle = "#7c7c8a";
      ctx.font = "bold 14px Inter, sans-serif";
      ctx.fillText(label, x + 22, y + 96);
    });

    // Top Games
    ctx.fillStyle = "#7c7c8a";
    ctx.font = "bold 15px Inter, sans-serif";
    ctx.fillText("FEATURED GAMES", 72, 434);

    featuredGames.forEach((g, idx) => {
      const x = 72 + idx * 362;
      const y = 454;
      ctx.fillStyle = "#14141a";
      ctx.fillRect(x, y, 342, 92);
      ctx.strokeStyle = "rgba(255,255,255,0.08)";
      ctx.strokeRect(x, y, 342, 92);

      ctx.fillStyle = "#ffffff";
      ctx.font = "bold 20px Inter, sans-serif";
      ctx.fillText(g.title.slice(0, 24), x + 20, y + 40);

      ctx.fillStyle = accent;
      ctx.font = "16px Inter, sans-serif";
      ctx.fillText(formatDuration(g.totalPlaytimeSeconds), x + 20, y + 70);
    });

    const link = document.createElement("a");
    link.download = `${(displayName || "player").toLowerCase().replace(/\s+/g, "-")}-gamer-card.png`;
    link.href = canvas.toDataURL("image/png");
    link.click();
  }

  async function handleSaveUsername(e: React.FormEvent) {
    e.preventDefault();
    setStatusMsg(null);
    try {
      const updated = await setPeerUsername(
        usernameInput.trim() || null,
        discoverable
      );
      setPeerIdentity(updated);
      setStatusMsg("Cryptographic username & discovery preference saved.");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleExportBackup() {
    setStatusMsg(null);
    try {
      const json = await exportEncryptedIdentityBackup(backupPassphrase);
      const blob = new Blob([json], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${peerIdentity?.gamerId ?? "ugc-identity"}.ugcid`;
      a.click();
      URL.revokeObjectURL(url);
      setBackupPassphrase("");
      setStatusMsg("Encrypted identity backup downloaded (.ugcid).");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleImportBackup(e: React.FormEvent) {
    e.preventDefault();
    setStatusMsg(null);
    try {
      const info = await importEncryptedIdentityBackup(
        importBackupText,
        importPassphrase
      );
      setPeerIdentity(info);
      setImportBackupText("");
      setImportPassphrase("");
      await onUpdated();
      await loadIdentity();
      setStatusMsg("Identity restored and activated from encrypted backup.");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : String(err));
    }
  }

  const avatarSrc = assetUrl(avatarPath);

  return (
    <div className="h-full overflow-y-auto p-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-white">
            Personal Gamer Profile
          </h1>
          <p className="mt-0.5 text-xs text-[#7c7c8a]">
            Stored 100% locally on your device. Export a shareable PNG card
            anytime.
          </p>
        </div>

        <button
          type="button"
          onClick={exportProfileCardPng}
          className="flex h-8 items-center gap-1.5 rounded-lg bg-[#e11d74] px-3.5 text-xs font-medium text-white hover:opacity-90"
        >
          <Download className="h-3.5 w-3.5" />
          Export PNG Card
        </button>
      </div>

      <div className="mt-5 grid grid-cols-1 gap-5 lg:grid-cols-2">
        {/* Profile Form */}
        <form
          onSubmit={handleSave}
          className="space-y-4 rounded-xl border border-white/[0.07] bg-[#131319] p-5"
        >
          <h2 className="text-sm font-semibold text-white">Identity</h2>

          <div className="flex items-center gap-4">
            <div className="h-14 w-14 shrink-0 overflow-hidden rounded-xl border border-white/10 bg-[#1a1a22]">
              {avatarSrc ? (
                <img
                  src={avatarSrc}
                  alt={displayName}
                  className="h-full w-full object-cover"
                />
              ) : (
                <div className="flex h-full w-full items-center justify-center text-lg font-bold text-white">
                  {displayName.slice(0, 1).toUpperCase()}
                </div>
              )}
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() =>
                  void pickNativePath("image")
                    .then(async (p) => {
                      if (!p) return;
                      const cached = await setProfileAvatar(p);
                      setAvatarPath(cached);
                      await onUpdated();
                      setStatusMsg("Profile picture updated and cached locally.");
                    })
                    .catch((err) =>
                      setStatusMsg(
                        err instanceof Error ? err.message : String(err)
                      )
                    )
                }
                className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs text-white hover:bg-[#22222c]"
              >
                <ImagePlus className="h-3.5 w-3.5" />
                {avatarPath ? "Change Avatar" : "Choose Avatar Image"}
              </button>
              {avatarPath && (
                <button
                  type="button"
                  onClick={() => {
                    setAvatarPath(null);
                    void updateLocalProfile({
                      displayName,
                      avatarPath: null,
                      bio: bio.trim() || null,
                      featuredGameIds: featuredIds,
                      cardTheme,
                    }).then(onUpdated);
                  }}
                  className="flex items-center gap-1 rounded-lg border border-rose-500/20 px-2.5 py-1.5 text-xs text-rose-300 hover:bg-rose-500/15"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  Remove
                </button>
              )}
            </div>
          </div>

          <div>
            <label className="mb-1 block text-[11px] text-[#8e8e9c]">
              Display Name
            </label>
            <input
              required
              value={displayName}
              onChange={(e) => setDisplayName(e.target.value)}
              className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
            />
          </div>

          <div>
            <label className="mb-1 block text-[11px] text-[#8e8e9c]">
              Bio / Tagline
            </label>
            <textarea
              rows={2}
              value={bio}
              onChange={(e) => setBio(e.target.value)}
              placeholder="Indie metroidvania & RPG enjoyer..."
              className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
            />
          </div>

          <div>
            <label className="mb-1 block text-[11px] text-[#8e8e9c]">
              Card Accent Theme
            </label>
            <select
              value={cardTheme}
              onChange={(e) => setCardTheme(e.target.value)}
              className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none"
            >
              <option value="obsidian">Obsidian Rose</option>
              <option value="crimson">Crimson</option>
              <option value="emerald">Emerald</option>
              <option value="slate">Slate Cyan</option>
            </select>
          </div>

          {games.length > 0 && (
            <div>
              <label className="mb-1.5 block text-[11px] text-[#8e8e9c]">
                Featured Games on Card (up to 3)
              </label>
              <div className="flex max-h-32 flex-wrap gap-1.5 overflow-y-auto">
                {games.map((g) => {
                  const selected = featuredIds.includes(g.id);
                  return (
                    <button
                      key={g.id}
                      type="button"
                      onClick={() =>
                        setFeaturedIds((prev) =>
                          selected
                            ? prev.filter((x) => x !== g.id)
                            : prev.length < 3
                              ? [...prev, g.id]
                              : [...prev.slice(1), g.id]
                        )
                      }
                      className={`rounded-md border px-2 py-1 text-[11px] ${
                        selected
                          ? "border-[#e11d74] bg-[#e11d74]/20 text-white"
                          : "border-white/10 bg-[#0e0e13] text-[#8e8e9c]"
                      }`}
                    >
                      {g.title}
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {statusMsg && (
            <div className="text-xs text-emerald-400">{statusMsg}</div>
          )}

          <button
            type="submit"
            disabled={saving}
            className="flex items-center gap-1.5 rounded-lg bg-white/10 px-4 py-2 text-xs font-medium text-white hover:bg-white/15"
          >
            <Save className="h-3.5 w-3.5" />
            {saving ? "Saving..." : "Save Profile"}
          </button>
        </form>

        {/* Live Card Preview */}
        <div className="rounded-xl border border-white/[0.08] bg-gradient-to-br from-[#1b121a] via-[#121218] to-[#0b0b0f] p-6">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-lg font-bold text-white">
                {displayName || "Player"}
              </div>
              <div className="text-xs text-[#a1a1aa]">
                Level {level} · {xpTotal.toLocaleString()} XP
              </div>
            </div>
            <span className="rounded-md bg-white/[0.06] px-2.5 py-1 text-[10px] font-semibold tracking-wider text-[#b4b4c0] uppercase">
              Card Preview
            </span>
          </div>

          {bio && <p className="mt-3 text-xs text-[#c4c4d0]">{bio}</p>}

          <div className="mt-5 grid grid-cols-2 gap-3 sm:grid-cols-4">
            <div className="rounded-lg border border-white/[0.07] bg-[#101015]/80 p-3">
              <div className="tabular-nums text-base font-bold text-white">
                {formatDuration(summary.totalPlaytimeSeconds)}
              </div>
              <div className="text-[10px] text-[#7c7c8a]">Hours</div>
            </div>
            <div className="rounded-lg border border-white/[0.07] bg-[#101015]/80 p-3">
              <div className="tabular-nums text-base font-bold text-white">
                {summary.totalGamesPlayed}
              </div>
              <div className="text-[10px] text-[#7c7c8a]">Played</div>
            </div>
            <div className="rounded-lg border border-white/[0.07] bg-[#101015]/80 p-3">
              <div className="tabular-nums text-base font-bold text-white">
                {summary.totalCompletedGames}
              </div>
              <div className="text-[10px] text-[#7c7c8a]">Completed</div>
            </div>
            <div className="rounded-lg border border-white/[0.07] bg-[#101015]/80 p-3">
              <div className="tabular-nums text-base font-bold text-white">
                {summary.totalSessions}
              </div>
              <div className="text-[10px] text-[#7c7c8a]">Sessions</div>
            </div>
          </div>

          <div className="mt-5">
            <div className="text-[10px] font-semibold tracking-wider text-[#7c7c8a] uppercase">
              Featured Games
            </div>
            <div className="mt-2 grid grid-cols-3 gap-2.5">
              {featuredGames.length === 0 ? (
                <div className="col-span-3 text-xs text-[#6e6e7c]">
                  Register games to feature them on your card.
                </div>
              ) : (
                featuredGames.map((g) => (
                  <div
                    key={g.id}
                    className="rounded-lg border border-white/[0.06] bg-[#101015]/90 p-2.5"
                  >
                    <div className="truncate text-xs font-medium text-white">
                      {g.title}
                    </div>
                    <div className="tabular-nums mt-1 text-[11px] text-[#f472b6]">
                      {formatDuration(g.totalPlaytimeSeconds)}
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Cryptographic Identity & Portability */}
      {peerIdentity && (
        <div className="mt-5 grid grid-cols-1 gap-5 lg:grid-cols-2">
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-sm font-semibold text-white">
                <ShieldCheck className="h-4 w-4 text-emerald-400" />
                Cryptographic Gamer Identity (Ed25519)
              </div>
              <span className="rounded bg-white/[0.06] px-2 py-0.5 text-[10px] text-[#a1a1aa]">
                Storage: {peerIdentity.keyStorageMode}
              </span>
            </div>

            <div className="mt-3 space-y-2 rounded-lg border border-white/[0.06] bg-[#0e0e13] p-3 text-xs">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[#7c7c8a]">Gamer ID</span>
                <button
                  type="button"
                  onClick={() => {
                    void navigator.clipboard?.writeText(peerIdentity.gamerId);
                    setStatusMsg("Gamer ID copied.");
                  }}
                  className="flex items-center gap-1 font-mono text-white hover:text-[#f472b6]"
                >
                  {peerIdentity.gamerId}
                  <Copy className="h-3 w-3" />
                </button>
              </div>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[#7c7c8a]">Fingerprint</span>
                <span className="font-mono text-emerald-300">
                  #{peerIdentity.identityFingerprint}
                </span>
              </div>
              <div>
                <span className="text-[#7c7c8a]">Permanent Peer ID</span>
                <div className="mt-0.5 break-all font-mono text-[10px] text-[#b4b4c0]">
                  {peerIdentity.peerId}
                </div>
              </div>
            </div>

            <form onSubmit={handleSaveUsername} className="mt-4 space-y-3">
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Username Alias (resolved via signed DHT records, authenticated by Peer ID)
                </label>
                <div className="flex gap-2">
                  <input
                    value={usernameInput}
                    onChange={(e) => setUsernameInput(e.target.value)}
                    placeholder="mayank7"
                    className="flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-1.5 text-xs text-white outline-none focus:border-[#e11d74]"
                  />
                  <button
                    type="submit"
                    className="rounded-lg bg-white/10 px-3 py-1.5 text-xs font-medium text-white hover:bg-white/15"
                  >
                    Save Alias
                  </button>
                </div>
              </div>

              <label className="flex cursor-pointer items-start gap-2.5 text-xs text-[#b4b4c0]">
                <input
                  type="checkbox"
                  checked={discoverable}
                  onChange={(e) => setDiscoverable(e.target.checked)}
                  className="mt-0.5"
                />
                <span>
                  Opt in to Kademlia DHT username discovery (lets friends search{" "}
                  <span className="font-mono text-white">
                    @{usernameInput || "username"}
                  </span>{" "}
                  with collision fingerprint{" "}
                  <span className="font-mono text-emerald-300">
                    #{peerIdentity.identityFingerprint}
                  </span>
                  ).
                </span>
              </label>
            </form>
          </div>

          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <div className="flex items-center gap-2 text-sm font-semibold text-white">
              <KeyRound className="h-4 w-4 text-[#f472b6]" />
              Encrypted Backup, Migration & Devices
            </div>
            <p className="mt-1 text-[11px] text-[#7c7c8a]">
              Private keys never leave your device unencrypted. Back up with
              Argon2id + ChaCha20-Poly1305 to migrate to another PC.
            </p>

            <div className="mt-3 flex gap-2">
              <input
                type="password"
                value={backupPassphrase}
                onChange={(e) => setBackupPassphrase(e.target.value)}
                placeholder="Backup passphrase (8+ chars)"
                className="flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-1.5 text-xs text-white outline-none"
              />
              <button
                type="button"
                onClick={() => void handleExportBackup()}
                className="flex items-center gap-1.5 rounded-lg bg-[#e11d74] px-3 py-1.5 text-xs font-medium text-white hover:opacity-90"
              >
                <Download className="h-3.5 w-3.5" />
                Export Key
              </button>
            </div>

            <form onSubmit={handleImportBackup} className="mt-4 space-y-2 border-t border-white/[0.06] pt-3">
              <textarea
                rows={2}
                value={importBackupText}
                onChange={(e) => setImportBackupText(e.target.value)}
                placeholder="Paste .ugcid encrypted backup JSON to migrate/restore identity..."
                className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-1.5 font-mono text-[10px] text-white outline-none"
              />
              <div className="flex gap-2">
                <input
                  type="password"
                  value={importPassphrase}
                  onChange={(e) => setImportPassphrase(e.target.value)}
                  placeholder="Restore passphrase"
                  className="flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-1.5 text-xs text-white outline-none"
                />
                <button
                  type="submit"
                  className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs text-white hover:bg-[#22222c]"
                >
                  <Upload className="h-3.5 w-3.5" />
                  Import Identity
                </button>
              </div>
            </form>

            {devices.length > 0 && (
              <div className="mt-4 border-t border-white/[0.06] pt-3">
                <div className="text-[11px] font-semibold text-[#8e8e9c] uppercase">
                  Registered Devices ({devices.length})
                </div>
                <div className="mt-2 space-y-1.5">
                  {devices.map((d) => (
                    <div
                      key={d.id}
                      className="flex items-center justify-between rounded border border-white/[0.05] bg-[#0e0e13] px-2.5 py-1.5 text-[11px]"
                    >
                      <span className="truncate text-white">
                        {d.deviceLabel}{" "}
                        <span className="font-mono text-[#6e6e7c]">
                          ({d.devicePeerId.slice(0, 14)}...)
                        </span>
                      </span>
                      {d.isRevoked ? (
                        <span className="text-rose-400">Revoked</span>
                      ) : (
                        <button
                          type="button"
                          onClick={() =>
                            void revokeIdentityDevice(d.id).then(loadIdentity)
                          }
                          className="text-[#8e8e9c] hover:text-rose-300"
                        >
                          Revoke
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
