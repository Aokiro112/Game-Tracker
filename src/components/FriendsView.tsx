import {
  Activity,
  Ban,
  Check,
  Copy,
  Globe,
  Link2,
  QrCode,
  RefreshCw,
  Search,
  Shield,
  SlidersHorizontal,
  Trophy,
  UserMinus,
  UserPlus,
  Users,
  Wifi,
  WifiOff,
  X,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type {
  FriendComparisonResult,
  FriendContact,
  GeneratedInviteResult,
  LeaderboardRow,
  SharingPermission,
  SharingVisibility,
  SignedDiscoveryRecord,
  SocialBootstrapPayload,
} from "../types/companion";
import {
  blockPeer,
  compareWithFriend,
  formatDateShort,
  formatDuration,
  generateFriendInvite,
  getFriendsLeaderboard,
  getSocialBootstrap,
  removeFriend,
  respondFriendRequest,
  searchDhtUser,
  sendFriendRequest,
  setP2pEnabled,
  subscribeP2pUpdates,
  syncFriendNow,
  unblockPeer,
  upsertSharingPermission,
} from "../lib/api";

type FriendsSubTab = "friends" | "leaderboard" | "feed" | "blocked";

export function FriendsView() {
  const [social, setSocial] = useState<SocialBootstrapPayload | null>(null);
  const [subTab, setSubTab] = useState<FriendsSubTab>("friends");
  const [leaderboard, setLeaderboard] = useState<LeaderboardRow[]>([]);
  const [leaderSort, setLeaderSort] = useState<
    "total" | "weekly" | "monthly" | "completed"
  >("total");
  const [inviteModal, setInviteModal] = useState<GeneratedInviteResult | null>(
    null
  );
  const [targetInput, setTargetInput] = useState("");
  const [requestMsg, setRequestMsg] = useState("");
  const [dhtResult, setDhtResult] = useState<SignedDiscoveryRecord | null>(
    null
  );
  const [selectedFriend, setSelectedFriend] =
    useState<FriendComparisonResult | null>(null);
  const [editingPerm, setEditingPerm] = useState<SharingPermission | null>(
    null
  );
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const loadSocial = useCallback(async () => {
    try {
      const data = await getSocialBootstrap();
      setSocial(data);
      const lb = await getFriendsLeaderboard();
      setLeaderboard(lb);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadSocial();
  }, [loadSocial]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void subscribeP2pUpdates(() => {
      void loadSocial();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, [loadSocial]);

  async function handleToggleP2p() {
    if (!social) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await setP2pEnabled(!social.p2pStatus.running);
      await loadSocial();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleGenerateInvite() {
    setBusy(true);
    setErrorMsg(null);
    try {
      const res = await generateFriendInvite(72);
      setInviteModal(res);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleSearchDht() {
    if (!targetInput.trim()) return;
    setBusy(true);
    setErrorMsg(null);
    setDhtResult(null);
    try {
      const res = await searchDhtUser(targetInput);
      setDhtResult(res);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleSendRequest(e: React.FormEvent) {
    e.preventDefault();
    if (!targetInput.trim()) return;
    setBusy(true);
    setErrorMsg(null);
    setNotice(null);
    try {
      await sendFriendRequest(
        targetInput,
        requestMsg.trim() || undefined
      );
      setTargetInput("");
      setRequestMsg("");
      setDhtResult(null);
      setNotice("Signed friend request sent (or queued for peer delivery).");
      await loadSocial();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleRespond(requestId: string, accept: boolean) {
    setBusy(true);
    setErrorMsg(null);
    try {
      await respondFriendRequest(requestId, accept);
      await loadSocial();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleOpenComparison(friend: FriendContact) {
    setErrorMsg(null);
    const comp = await compareWithFriend(friend.peerId);
    setSelectedFriend(comp);
    const existingPerm = social?.permissions.find(
      (p) => p.scopeType === "friend" && p.targetId === friend.peerId
    );
    const globalPerm = social?.permissions.find(
      (p) => p.scopeType === "global" && p.targetId === "default"
    );
    if (existingPerm) {
      setEditingPerm(existingPerm);
    } else if (globalPerm) {
      setEditingPerm({
        ...globalPerm,
        id: "",
        scopeType: "friend",
        targetId: friend.peerId,
      });
    }
  }

  async function handleSavePermission() {
    if (!editingPerm) return;
    setBusy(true);
    try {
      await upsertSharingPermission(editingPerm);
      setNotice("Sharing permissions updated.");
      await loadSocial();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  if (!social) {
    return (
      <div className="flex h-full items-center justify-center text-xs text-[#7c7c8a]">
        Loading decentralized social state...
      </div>
    );
  }

  const incomingRequests = social.requests.filter(
    (r) => r.direction === "incoming" && r.status === "pending"
  );
  const outgoingRequests = social.requests.filter(
    (r) => r.direction === "outgoing" && r.status === "pending"
  );

  const sortedLeaderboard = [...leaderboard].sort((a, b) => {
    if (leaderSort === "weekly")
      return b.weeklyPlaytimeSeconds - a.weeklyPlaytimeSeconds;
    if (leaderSort === "monthly")
      return b.monthlyPlaytimeSeconds - a.monthlyPlaytimeSeconds;
    if (leaderSort === "completed")
      return b.completedGamesCount - a.completedGamesCount;
    return b.totalPlaytimeSeconds - a.totalPlaytimeSeconds;
  });

  return (
    <div className="flex h-full flex-col overflow-hidden">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.06] px-6 py-4">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-white">
            Friends & P2P Network
          </h1>
          <p className="mt-0.5 text-xs text-[#7c7c8a]">
            Direct encrypted peer-to-peer connections across networks. Zero
            central game-history server.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="flex items-center gap-2 rounded-lg border border-white/[0.08] bg-[#14141a] px-3 py-1.5 text-xs">
            {social.p2pStatus.running ? (
              <Wifi className="h-3.5 w-3.5 text-emerald-400" />
            ) : (
              <WifiOff className="h-3.5 w-3.5 text-[#7c7c8a]" />
            )}
            <span className="text-[#d4d4dc]">
              {social.p2pStatus.running
                ? `Online · ${social.p2pStatus.relayReservations.length} relay(s) · ${social.p2pStatus.connectedPeers.length} peer(s)`
                : "P2P Dormant"}
            </span>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleToggleP2p()}
              className={`ml-1 rounded px-2 py-0.5 text-[11px] font-medium ${
                social.p2pStatus.running
                  ? "bg-white/10 text-white hover:bg-white/15"
                  : "bg-[#e11d74] text-white hover:opacity-90"
              }`}
            >
              {social.p2pStatus.running ? "Go Dormant" : "Connect P2P"}
            </button>
          </div>

          <button
            type="button"
            onClick={() => void handleGenerateInvite()}
            className="flex h-8 items-center gap-1.5 rounded-lg bg-[#e11d74] px-3.5 text-xs font-medium text-white hover:opacity-90"
          >
            <QrCode className="h-3.5 w-3.5" />
            My Invite & QR
          </button>
        </div>
      </div>

      {/* Sub-navigation */}
      <div className="flex items-center gap-1 border-b border-white/[0.06] px-6 py-2">
        {(
          [
            ["friends", `Friends (${social.friends.length})`, Users],
            ["leaderboard", "Leaderboard", Trophy],
            ["feed", "Activity Feed", Activity],
            ["blocked", `Blocked (${social.blocked.length})`, Ban],
          ] as const
        ).map(([id, label, Icon]) => (
          <button
            key={id}
            type="button"
            onClick={() => setSubTab(id)}
            className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors ${
              subTab === id
                ? "bg-[#1c1c24] text-white"
                : "text-[#8e8e9c] hover:bg-white/[0.04] hover:text-white"
            }`}
          >
            <Icon className="h-3.5 w-3.5" />
            {label}
          </button>
        ))}
      </div>

      <div className="flex-1 overflow-y-auto p-6">
        {!social.p2pStatus.running && (
          <div className="mb-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-500/25 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200">
            <span>
              P2P Networking is currently dormant. Turn on{" "}
              <strong>Connect P2P</strong> so friends across the internet can
              deliver incoming friend requests and sync stats to you.
            </span>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleToggleP2p()}
              className="rounded-lg bg-amber-400 px-3 py-1 text-[11px] font-semibold text-black hover:opacity-90"
            >
              Connect P2P Now
            </button>
          </div>
        )}
        {notice && (
          <div className="mb-4 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-300">
            {notice}
          </div>
        )}
        {errorMsg && (
          <div className="mb-4 rounded-xl border border-rose-500/25 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-300">
            {errorMsg}
          </div>
        )}

        {subTab === "friends" && (
          <div className="space-y-5">
            {/* Add Friend / DHT Search */}
            <form
              onSubmit={handleSendRequest}
              className="rounded-xl border border-white/[0.07] bg-[#131319] p-5"
            >
              <div className="flex items-center justify-between gap-2">
                <div>
                  <h2 className="text-sm font-semibold text-white">
                    Add Friend
                  </h2>
                  <p className="mt-0.5 text-[11px] text-[#7c7c8a]">
                    Paste a signed invite link (`ugc://invite/...`), search an
                    opt-in `@username` on Kademlia DHT, or enter a Peer ID.
                  </p>
                </div>
                <span className="font-mono text-[11px] text-[#8e8e9c]">
                  Your ID: {social.identity.gamerId}
                </span>
              </div>

              <div className="mt-3 flex flex-wrap gap-2">
                <input
                  value={targetInput}
                  onChange={(e) => setTargetInput(e.target.value)}
                  placeholder="ugc://invite/... or @aditya or 12D3KooW..."
                  className="min-w-[260px] flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
                <input
                  value={requestMsg}
                  onChange={(e) => setRequestMsg(e.target.value)}
                  placeholder="Optional message..."
                  className="w-48 rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
                <button
                  type="button"
                  disabled={busy || !targetInput.trim()}
                  onClick={() => void handleSearchDht()}
                  className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-2 text-xs font-medium text-white hover:bg-[#22222c] disabled:opacity-50"
                >
                  <Search className="h-3.5 w-3.5" />
                  Lookup DHT
                </button>
                <button
                  type="submit"
                  disabled={busy || !targetInput.trim()}
                  className="flex items-center gap-1.5 rounded-lg bg-[#e11d74] px-4 py-2 text-xs font-medium text-white hover:opacity-90 disabled:opacity-50"
                >
                  <UserPlus className="h-3.5 w-3.5" />
                  Send Request
                </button>
              </div>

              {dhtResult && (
                <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-lg border border-emerald-500/25 bg-emerald-500/10 px-3.5 py-2.5 text-xs">
                  <div>
                    <div className="font-medium text-white">
                      Verified Signed Record:{" "}
                      {dhtResult.username
                        ? `@${dhtResult.username}`
                        : dhtResult.gamerId}{" "}
                      <span className="font-mono text-[11px] text-emerald-300">
                        #{dhtResult.identityFingerprint}
                      </span>
                    </div>
                    <div className="font-mono text-[11px] text-[#9a9aa6]">
                      {dhtResult.peerId} · {dhtResult.addrs.length} address(es)
                    </div>
                  </div>
                  <span className="text-[11px] text-emerald-300">
                    Click &ldquo;Send Request&rdquo; to connect
                  </span>
                </div>
              )}
            </form>

            {/* Incoming & Outgoing Requests */}
            {(incomingRequests.length > 0 || outgoingRequests.length > 0) && (
              <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
                {incomingRequests.length > 0 && (
                  <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
                    <h3 className="text-xs font-semibold tracking-wider text-[#a1a1aa] uppercase">
                      Incoming Requests ({incomingRequests.length})
                    </h3>
                    <div className="mt-3 space-y-2">
                      {incomingRequests.map((req) => (
                        <div
                          key={req.id}
                          className="flex items-center justify-between gap-3 rounded-lg border border-white/[0.06] bg-[#0e0e13] p-3 text-xs"
                        >
                          <div className="min-w-0">
                            <div className="font-medium text-white">
                              {req.displayName}{" "}
                              {req.username && (
                                <span className="text-[#8e8e9c]">
                                  @{req.username}#{req.identityFingerprint}
                                </span>
                              )}
                            </div>
                            <div className="truncate font-mono text-[10px] text-[#6e6e7c]">
                              {req.gamerId}
                            </div>
                            {req.message && (
                              <div className="mt-1 text-[11px] text-[#b4b4c0]">
                                &ldquo;{req.message}&rdquo;
                              </div>
                            )}
                          </div>
                          <div className="flex items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => void handleRespond(req.id, true)}
                              className="rounded-md bg-emerald-500/20 p-1.5 text-emerald-300 hover:bg-emerald-500/30"
                              title="Accept"
                            >
                              <Check className="h-3.5 w-3.5" />
                            </button>
                            <button
                              type="button"
                              onClick={() => void handleRespond(req.id, false)}
                              className="rounded-md bg-rose-500/20 p-1.5 text-rose-300 hover:bg-rose-500/30"
                              title="Reject"
                            >
                              <X className="h-3.5 w-3.5" />
                            </button>
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {outgoingRequests.length > 0 && (
                  <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
                    <h3 className="text-xs font-semibold tracking-wider text-[#a1a1aa] uppercase">
                      Outgoing Pending ({outgoingRequests.length})
                    </h3>
                    <div className="mt-3 space-y-2">
                      {outgoingRequests.map((req) => (
                        <div
                          key={req.id}
                          className="flex items-center justify-between gap-3 rounded-lg border border-white/[0.06] bg-[#0e0e13] p-3 text-xs"
                        >
                          <div className="min-w-0">
                            <div className="font-medium text-white">
                              {req.displayName}
                            </div>
                            <div className="truncate font-mono text-[10px] text-[#6e6e7c]">
                              {req.gamerId} · waiting for acceptance
                            </div>
                          </div>
                          <span className="rounded bg-amber-500/15 px-2 py-0.5 text-[10px] text-amber-300">
                            Pending
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* Friends Grid */}
            {social.friends.length === 0 ? (
              <div className="rounded-xl border border-dashed border-white/10 bg-[#121217] p-8 text-center">
                <Users className="mx-auto h-7 w-7 text-[#6e6e7c]" />
                <p className="mt-2 text-xs font-medium text-white">
                  No friends connected yet
                </p>
                <p className="mt-1 text-[11px] text-[#7c7c8a]">
                  Share your Invite & QR code or enter a friend&apos;s invite
                  above to establish an encrypted P2P connection.
                </p>
              </div>
            ) : (
              <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
                {social.friends.map((friend) => {
                  const snap = social.snapshots[friend.peerId];
                  return (
                    <div
                      key={friend.peerId}
                      className="rounded-xl border border-white/[0.07] bg-[#131319] p-4"
                    >
                      <div className="flex items-start justify-between gap-3">
                        <div className="flex min-w-0 items-center gap-3">
                          {friend.avatarB64 ? (
                            <img
                              src={`data:image/jpeg;base64,${friend.avatarB64}`}
                              alt={friend.displayName}
                              className="h-11 w-11 shrink-0 rounded-xl border border-white/10 object-cover"
                            />
                          ) : (
                            <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-white/10 bg-[#1b1b24] text-sm font-bold text-white">
                              {friend.displayName.slice(0, 1).toUpperCase()}
                            </div>
                          )}
                          <div className="min-w-0">
                            <div className="flex items-center gap-2">
                              <span className="truncate text-sm font-semibold text-white">
                                {friend.displayName}
                              </span>
                              <ConnectionBadge status={friend.connectionStatus} />
                            </div>
                            <div className="truncate text-[11px] text-[#8e8e9c]">
                              {friend.username
                                ? `@${friend.username}#${friend.identityFingerprint}`
                                : friend.gamerId}
                            </div>
                            <div className="mt-0.5 text-[10px] text-[#6e6e7c]">
                              Last synced:{" "}
                              {friend.lastSyncUtc
                                ? new Date(friend.lastSyncUtc).toLocaleString()
                                : "Never"}
                            </div>
                          </div>
                        </div>

                        <div className="flex items-center gap-1">
                          <button
                            type="button"
                            onClick={() =>
                              void syncFriendNow(friend.peerId).then(loadSocial)
                            }
                            title="Sync now"
                            className="rounded-lg border border-white/10 p-1.5 text-[#a1a1aa] hover:bg-white/[0.06] hover:text-white"
                          >
                            <RefreshCw className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => void handleOpenComparison(friend)}
                            title="Compare stats & permissions"
                            className="rounded-lg border border-white/10 p-1.5 text-[#a1a1aa] hover:bg-white/[0.06] hover:text-white"
                          >
                            <SlidersHorizontal className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              void removeFriend(friend.peerId).then(loadSocial)
                            }
                            title="Remove friend"
                            className="rounded-lg border border-white/10 p-1.5 text-[#a1a1aa] hover:bg-rose-500/15 hover:text-rose-300"
                          >
                            <UserMinus className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              void blockPeer(friend.peerId).then(loadSocial)
                            }
                            title="Block peer"
                            className="rounded-lg border border-white/10 p-1.5 text-[#a1a1aa] hover:bg-rose-500/15 hover:text-rose-300"
                          >
                            <Ban className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>

                      {snap ? (
                        <div className="mt-3 grid grid-cols-3 gap-2 rounded-lg border border-white/[0.05] bg-[#0e0e13] p-2.5 text-xs">
                          <div>
                            <div className="text-[10px] text-[#7c7c8a]">
                              Total Time
                            </div>
                            <div className="tabular-nums font-semibold text-white">
                              {snap.totalPlaytimeSeconds !== null
                                ? formatDuration(snap.totalPlaytimeSeconds)
                                : "Private"}
                            </div>
                          </div>
                          <div>
                            <div className="text-[10px] text-[#7c7c8a]">
                              Completed
                            </div>
                            <div className="tabular-nums font-semibold text-white">
                              {snap.completedGamesCount ?? "Private"}
                            </div>
                          </div>
                          <div>
                            <div className="text-[10px] text-[#7c7c8a]">
                              Playing
                            </div>
                            <div className="truncate font-medium text-[#f472b6]">
                              {snap.currentlyPlayingTitle ?? "—"}
                            </div>
                          </div>
                        </div>
                      ) : (
                        <div className="mt-3 rounded-lg border border-white/[0.05] bg-[#0e0e13] px-3 py-2 text-[11px] text-[#6e6e7c]">
                          No verified snapshot received yet.
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {subTab === "leaderboard" && (
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="text-sm font-semibold text-white">
                  Private Friends Leaderboard
                </h2>
                <p className="text-[11px] text-[#7c7c8a]">
                  Calculated locally from your verified stats and approved
                  friend snapshots.
                </p>
              </div>
              <div className="flex gap-1 rounded-lg border border-white/[0.06] bg-[#0e0e13] p-0.5 text-xs">
                {(
                  [
                    ["total", "Total Hours"],
                    ["weekly", "Weekly"],
                    ["monthly", "Monthly"],
                    ["completed", "Completed"],
                  ] as const
                ).map(([k, lbl]) => (
                  <button
                    key={k}
                    type="button"
                    onClick={() => setLeaderSort(k)}
                    className={`rounded-md px-2.5 py-1 ${
                      leaderSort === k
                        ? "bg-[#22222c] text-white"
                        : "text-[#7c7c8a]"
                    }`}
                  >
                    {lbl}
                  </button>
                ))}
              </div>
            </div>

            <div className="mt-4 divide-y divide-white/[0.05]">
              {sortedLeaderboard.map((row, idx) => (
                <div
                  key={row.peerId}
                  className="flex flex-wrap items-center justify-between gap-4 py-3 text-xs"
                >
                  <div className="flex items-center gap-3">
                    <span className="tabular-nums w-6 font-semibold text-[#6e6e7c]">
                      #{idx + 1}
                    </span>
                    <div>
                      <span className="font-medium text-white">
                        {row.displayName}
                      </span>
                      {row.isLocal && (
                        <span className="ml-2 rounded bg-[#e11d74]/20 px-1.5 py-0.5 text-[10px] text-[#f472b6]">
                          You
                        </span>
                      )}
                      <div className="text-[10px] text-[#6e6e7c]">
                        {row.lastSyncUtc
                          ? `Snapshot: ${formatDateShort(row.lastSyncUtc)}`
                          : "Not yet synced"}
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-5 text-[#a1a1aa]">
                    <span className="tabular-nums">
                      Week: {formatDuration(row.weeklyPlaytimeSeconds)}
                    </span>
                    <span className="tabular-nums">
                      Completed: {row.completedGamesCount}
                    </span>
                    <span className="tabular-nums font-semibold text-white">
                      {formatDuration(row.totalPlaytimeSeconds)}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}

        {subTab === "feed" && (
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <h2 className="text-sm font-semibold text-white">
              Friends Gaming Activity
            </h2>
            <p className="mt-0.5 text-[11px] text-[#7c7c8a]">
              Verified activity events shared by you and your connected friends.
            </p>
            <div className="mt-4 divide-y divide-white/[0.05]">
              {social.activityFeed.length === 0 ? (
                <p className="text-xs text-[#6e6e7c]">
                  No social activity events recorded yet.
                </p>
              ) : (
                social.activityFeed.map((evt) => (
                  <div
                    key={evt.id}
                    className="flex items-center justify-between gap-4 py-3 text-xs"
                  >
                    <div>
                      <span className="font-medium text-white">
                        {evt.actorDisplayName}
                      </span>{" "}
                      <span className="text-[#9a9aa6]">
                        {evt.eventType.replace(/_/g, " ")}
                      </span>{" "}
                      {evt.gameTitle && (
                        <span className="font-medium text-[#f472b6]">
                          {evt.gameTitle}
                        </span>
                      )}
                      {evt.durationSeconds ? (
                        <span className="ml-2 text-[#7c7c8a]">
                          ({formatDuration(evt.durationSeconds)})
                        </span>
                      ) : null}
                    </div>
                    <span className="text-[11px] text-[#6e6e7c]">
                      {new Date(evt.occurredAtUtc).toLocaleString()}
                    </span>
                  </div>
                ))
              )}
            </div>
          </div>
        )}

        {subTab === "blocked" && (
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
            <h2 className="text-sm font-semibold text-white">Blocked Peers</h2>
            <div className="mt-3 space-y-2">
              {social.blocked.length === 0 ? (
                <p className="text-xs text-[#6e6e7c]">No blocked peers.</p>
              ) : (
                social.blocked.map((b) => (
                  <div
                    key={b.peerId}
                    className="flex items-center justify-between rounded-lg border border-white/[0.06] bg-[#0e0e13] px-3.5 py-2.5 text-xs"
                  >
                    <div>
                      <div className="font-medium text-white">
                        {b.displayName ?? b.username ?? b.peerId}
                      </div>
                      <div className="font-mono text-[10px] text-[#6e6e7c]">
                        {b.peerId}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => void unblockPeer(b.peerId).then(loadSocial)}
                      className="rounded-lg border border-white/10 px-3 py-1 text-xs text-white hover:bg-white/10"
                    >
                      Unblock
                    </button>
                  </div>
                ))
              )}
            </div>
          </div>
        )}
      </div>

      {/* Invite & QR Modal */}
      {inviteModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
          <div className="w-full max-w-md rounded-xl border border-white/10 bg-[#14141a] p-5">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-white">
                Shareable Cryptographic Invite & QR
              </h3>
              <button
                type="button"
                onClick={() => setInviteModal(null)}
                className="text-[#8e8e9c] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div
              className="mx-auto mt-4 flex w-fit justify-center rounded-xl border border-white/10 bg-[#131319] p-3"
              dangerouslySetInnerHTML={{ __html: inviteModal.qrSvg }}
            />
            <p className="mt-3 text-[11px] text-[#8e8e9c]">
              Signed with your Ed25519 private key. Expires{" "}
              {new Date(inviteModal.expiresAtUtc).toLocaleString()}.
            </p>
            <div className="mt-2 flex items-center gap-2">
              <input
                readOnly
                value={inviteModal.inviteCode}
                className="flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1.5 font-mono text-[10px] text-[#d4d4dc]"
              />
              <button
                type="button"
                onClick={() => {
                  void navigator.clipboard?.writeText(inviteModal.inviteCode);
                  setNotice("Invite link copied to clipboard.");
                }}
                className="flex items-center gap-1 rounded-lg bg-[#e11d74] px-3 py-1.5 text-xs font-medium text-white"
              >
                <Copy className="h-3.5 w-3.5" />
                Copy
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Friend Comparison & Granular Permissions Modal */}
      {selectedFriend && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
          <div className="max-h-[88vh] w-full max-w-3xl overflow-y-auto rounded-xl border border-white/10 bg-[#131319] p-6">
            <div className="flex items-center justify-between border-b border-white/[0.06] pb-3">
              <div>
                <h3 className="text-base font-semibold text-white">
                  Compare with {selectedFriend.friend.displayName}
                </h3>
                <p className="text-[11px] text-[#7c7c8a]">
                  Last snapshot:{" "}
                  {selectedFriend.snapshot
                    ? new Date(
                        selectedFriend.snapshot.generatedAtUtc
                      ).toLocaleString()
                    : "No snapshot received yet"}
                </p>
              </div>
              <button
                type="button"
                onClick={() => {
                  setSelectedFriend(null);
                  setEditingPerm(null);
                }}
                className="rounded-lg p-1 text-[#8e8e9c] hover:bg-white/10 hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            {/* Side-by-side comparison */}
            <div className="mt-4 grid grid-cols-2 gap-3 sm:grid-cols-3">
              {[
                [
                  "Lifetime Hours",
                  formatDuration(selectedFriend.localTotalSeconds),
                  selectedFriend.snapshot?.totalPlaytimeSeconds !== null &&
                  selectedFriend.snapshot?.totalPlaytimeSeconds !== undefined
                    ? formatDuration(
                        selectedFriend.snapshot.totalPlaytimeSeconds
                      )
                    : "Private",
                ],
                [
                  "Weekly Activity",
                  formatDuration(selectedFriend.localWeeklySeconds),
                  selectedFriend.snapshot?.weeklyPlaytimeSeconds !== null &&
                  selectedFriend.snapshot?.weeklyPlaytimeSeconds !== undefined
                    ? formatDuration(
                        selectedFriend.snapshot.weeklyPlaytimeSeconds
                      )
                    : "Private",
                ],
                [
                  "Completed Games",
                  String(selectedFriend.localCompletedGames),
                  selectedFriend.snapshot?.completedGamesCount !== null &&
                  selectedFriend.snapshot?.completedGamesCount !== undefined
                    ? String(selectedFriend.snapshot.completedGamesCount)
                    : "Private",
                ],
              ].map(([label, you, them]) => (
                <div
                  key={label}
                  className="rounded-lg border border-white/[0.06] bg-[#0e0e13] p-3 text-xs"
                >
                  <div className="text-[10px] text-[#7c7c8a]">{label}</div>
                  <div className="mt-1.5 flex items-baseline justify-between">
                    <span className="tabular-nums font-semibold text-white">
                      You: {you}
                    </span>
                    <span className="tabular-nums font-semibold text-[#f472b6]">
                      {them}
                    </span>
                  </div>
                </div>
              ))}
            </div>

            {/* Shared Games Table */}
            <div className="mt-5">
              <h4 className="text-xs font-semibold tracking-wider text-[#a1a1aa] uppercase">
                Game Comparison (
                {selectedFriend.sharedGameComparisons.length})
              </h4>
              {selectedFriend.sharedGameComparisons.length === 0 ? (
                <p className="mt-2 text-xs text-[#6e6e7c]">
                  No shared game statistics available from this snapshot.
                </p>
              ) : (
                <div className="mt-2 max-h-52 overflow-y-auto rounded-lg border border-white/[0.06] bg-[#0e0e13]">
                  <table className="w-full text-left text-xs">
                    <thead className="border-b border-white/[0.06] text-[10px] text-[#7c7c8a] uppercase">
                      <tr>
                        <th className="px-3 py-2">Game</th>
                        <th className="px-3 py-2">You</th>
                        <th className="px-3 py-2">Friend</th>
                        <th className="px-3 py-2">Combined</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-white/[0.04]">
                      {selectedFriend.sharedGameComparisons.map((row) => (
                        <tr key={row.titleKey}>
                          <td className="px-3 py-2 font-medium text-white">
                            {row.title}
                          </td>
                          <td className="tabular-nums px-3 py-2 text-[#d4d4dc]">
                            {formatDuration(row.localSeconds)}
                          </td>
                          <td className="tabular-nums px-3 py-2 text-[#f472b6]">
                            {formatDuration(row.friendSeconds)}
                          </td>
                          <td className="tabular-nums px-3 py-2 font-semibold text-white">
                            {formatDuration(row.combinedSeconds)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>

            {/* Granular Sharing Permissions */}
            {editingPerm && (
              <div className="mt-5 rounded-xl border border-white/[0.07] bg-[#0e0e13] p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-xs font-semibold text-white">
                    <Shield className="h-3.5 w-3.5 text-[#e11d74]" />
                    Sharing Permissions for {selectedFriend.friend.displayName}
                  </div>
                  <select
                    value={editingPerm.visibility}
                    onChange={(e) =>
                      setEditingPerm({
                        ...editingPerm,
                        visibility: e.target.value as SharingVisibility,
                      })
                    }
                    className="rounded-lg border border-white/10 bg-[#14141a] px-2.5 py-1 text-xs text-white"
                  >
                    <option value="friends">Friends</option>
                    <option value="selected_friends">Selected Friends</option>
                    <option value="specific_circles">Specific Circles</option>
                    <option value="private">Private (Share Nothing)</option>
                  </select>
                </div>

                <div className="mt-3 grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-3">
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
                      ["shareIndividualGamePlaytime", "Per-Game Hours"],
                      ["shareCurrentlyPlaying", "Currently Playing"],
                      ["shareGamingActivity", "Activity Feed"],
                      ["shareMilestones", "Milestones & Streaks"],
                    ] as const
                  ).map(([field, label]) => (
                    <label
                      key={field}
                      className="flex cursor-pointer items-center gap-2 rounded border border-white/[0.05] bg-[#14141a] px-2.5 py-1.5 text-[#d4d4dc]"
                    >
                      <input
                        type="checkbox"
                        checked={editingPerm[field]}
                        onChange={(e) =>
                          setEditingPerm({
                            ...editingPerm,
                            [field]: e.target.checked,
                          })
                        }
                      />
                      {label}
                    </label>
                  ))}
                </div>

                <div className="mt-3 flex items-center justify-between">
                  <label className="flex items-center gap-2 text-xs text-rose-300">
                    <input
                      type="checkbox"
                      checked={editingPerm.revoked}
                      onChange={(e) =>
                        setEditingPerm({
                          ...editingPerm,
                          revoked: e.target.checked,
                        })
                      }
                    />
                    Revoke all future sync access for this friend
                  </label>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleSavePermission()}
                    className="rounded-lg bg-[#e11d74] px-3.5 py-1.5 text-xs font-medium text-white"
                  >
                    Save Permissions
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function ConnectionBadge({ status }: { status: string }) {
  const styles: Record<string, string> = {
    direct: "bg-emerald-500/15 text-emerald-300",
    relayed: "bg-sky-500/15 text-sky-300",
    hole_punching: "bg-amber-500/15 text-amber-300",
    connecting: "bg-amber-500/15 text-amber-300",
    unreachable: "bg-rose-500/15 text-rose-300",
    offline: "bg-white/[0.06] text-[#8e8e9c]",
  };
  const label =
    status === "direct"
      ? "Direct P2P"
      : status === "relayed"
        ? "Relayed"
        : status === "hole_punching"
          ? "Hole Punching"
          : status === "unreachable"
            ? "Unreachable"
            : status === "connecting"
              ? "Connecting"
              : "Offline";
  return (
    <span
      className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium ${
        styles[status] ?? styles.offline
      }`}
    >
      {status === "direct" ? (
        <Globe className="h-2.5 w-2.5" />
      ) : status === "relayed" ? (
        <Link2 className="h-2.5 w-2.5" />
      ) : null}
      {label}
    </span>
  );
}
