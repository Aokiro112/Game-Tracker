import {
  CheckCircle2,
  Copy,
  Layers,
  LogOut,
  Plus,
  RefreshCw,
  Trash2,
  UserPlus,
  Users,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type {
  GroupDashboard,
  SocialBootstrapPayload,
} from "../types/companion";
import {
  createGamingCircle,
  formatDuration,
  getCircleDashboard,
  getSocialBootstrap,
  inviteFriendToCircle,
  joinGamingCircleInvite,
  leaveGamingCircle,
  removeCircleMember,
  subscribeP2pUpdates,
  syncGamingCircle,
} from "../lib/api";

export function CirclesView() {
  const [social, setSocial] = useState<SocialBootstrapPayload | null>(null);
  const [selectedGroupId, setSelectedGroupId] = useState<string | null>(null);
  const [dashboard, setDashboard] = useState<GroupDashboard | null>(null);
  const [newName, setNewName] = useState("");
  const [newDesc, setNewDesc] = useState("");
  const [joinCode, setJoinCode] = useState("");
  const [inviteFriendId, setInviteFriendId] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const loadCircles = useCallback(async () => {
    try {
      const data = await getSocialBootstrap();
      setSocial(data);
      const activeId =
        selectedGroupId && data.circles.some((c) => c.id === selectedGroupId)
          ? selectedGroupId
          : data.circles[0]?.id ?? null;
      setSelectedGroupId(activeId);
      if (activeId) {
        const dash = await getCircleDashboard(activeId);
        setDashboard(dash);
      } else {
        setDashboard(null);
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }, [selectedGroupId]);

  useEffect(() => {
    void loadCircles();
  }, [loadCircles]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void subscribeP2pUpdates(() => {
      void loadCircles();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, [loadCircles]);

  async function handleSelectCircle(id: string) {
    setSelectedGroupId(id);
    const dash = await getCircleDashboard(id);
    setDashboard(dash);
  }

  async function handleCreateCircle(e: React.FormEvent) {
    e.preventDefault();
    if (!newName.trim()) return;
    setErrorMsg(null);
    try {
      const created = await createGamingCircle(
        newName,
        newDesc.trim() || undefined
      );
      setNewName("");
      setNewDesc("");
      setSelectedGroupId(created.id);
      setNotice(`Gaming Circle "${created.name}" created.`);
      await loadCircles();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleJoinCircle(e: React.FormEvent) {
    e.preventDefault();
    if (!joinCode.trim()) return;
    setErrorMsg(null);
    try {
      const joined = await joinGamingCircleInvite(joinCode);
      setJoinCode("");
      setSelectedGroupId(joined.id);
      setNotice(`Joined circle "${joined.name}".`);
      await loadCircles();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleInviteFriend() {
    if (!selectedGroupId || !inviteFriendId) return;
    setErrorMsg(null);
    try {
      await inviteFriendToCircle(selectedGroupId, inviteFriendId);
      setInviteFriendId("");
      setNotice("Member added and signed circle state synced.");
      await loadCircles();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }

  if (!social) {
    return (
      <div className="flex h-full items-center justify-center text-xs text-[#7c7c8a]">
        Loading Gaming Circles...
      </div>
    );
  }

  const eligibleFriends = social.friends.filter(
    (f) => !dashboard?.members.some((m) => m.member.peerId === f.peerId)
  );
  const isOwner =
    dashboard?.group.creatorPeerId === social.identity.peerId;

  return (
    <div className="flex h-full overflow-hidden">
      {/* Left Circles Sidebar */}
      <div className="flex w-72 shrink-0 flex-col border-r border-white/[0.06] bg-[#101015] p-4">
        <h1 className="text-base font-semibold text-white">Gaming Circles</h1>
        <p className="mt-0.5 text-[11px] text-[#7c7c8a]">
          Decentralized private groups with local stats aggregation.
        </p>

        <form onSubmit={handleCreateCircle} className="mt-4 space-y-2">
          <input
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            placeholder="New circle name..."
            className="w-full rounded-lg border border-white/10 bg-[#14141a] px-3 py-1.5 text-xs text-white outline-none focus:border-[#e11d74]"
          />
          <input
            value={newDesc}
            onChange={(e) => setNewDesc(e.target.value)}
            placeholder="Optional description..."
            className="w-full rounded-lg border border-white/10 bg-[#14141a] px-3 py-1.5 text-xs text-white outline-none focus:border-[#e11d74]"
          />
          <button
            type="submit"
            className="flex w-full items-center justify-center gap-1.5 rounded-lg bg-[#e11d74] py-1.5 text-xs font-medium text-white hover:opacity-90"
          >
            <Plus className="h-3.5 w-3.5" />
            Create Circle
          </button>
        </form>

        <form onSubmit={handleJoinCircle} className="mt-3 flex gap-1.5">
          <input
            value={joinCode}
            onChange={(e) => setJoinCode(e.target.value)}
            placeholder="Paste ugc://circle/..."
            className="min-w-0 flex-1 rounded-lg border border-white/10 bg-[#14141a] px-2.5 py-1.5 text-[11px] text-white outline-none"
          />
          <button
            type="submit"
            className="rounded-lg border border-white/10 bg-[#1a1a22] px-2.5 py-1.5 text-xs text-white hover:bg-[#22222c]"
          >
            Join
          </button>
        </form>

        <div className="mt-5 flex-1 space-y-1 overflow-y-auto">
          {social.circles.length === 0 ? (
            <p className="text-xs text-[#6e6e7c]">No circles yet.</p>
          ) : (
            social.circles.map((c) => (
              <button
                key={c.id}
                type="button"
                onClick={() => void handleSelectCircle(c.id)}
                className={`flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-xs transition-colors ${
                  selectedGroupId === c.id
                    ? "bg-[#1c1c24] font-medium text-white"
                    : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
                }`}
              >
                <span className="truncate">{c.name}</span>
                <span className="text-[10px] text-[#6e6e7c]">
                  v{c.stateVersion}
                </span>
              </button>
            ))
          )}
        </div>
      </div>

      {/* Main Circle Dashboard */}
      <div className="flex-1 overflow-y-auto p-6">
        {notice && (
          <div className="mb-4 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-4 py-2 text-xs text-emerald-300">
            {notice}
          </div>
        )}
        {errorMsg && (
          <div className="mb-4 rounded-xl border border-rose-500/25 bg-rose-500/10 px-4 py-2 text-xs text-rose-300">
            {errorMsg}
          </div>
        )}

        {!dashboard ? (
          <div className="flex h-full flex-col items-center justify-center text-center">
            <Layers className="h-8 w-8 text-[#6e6e7c]" />
            <p className="mt-2 text-sm font-medium text-white">
              Create or join a Gaming Circle
            </p>
            <p className="mt-1 max-w-md text-xs text-[#7c7c8a]">
              Combine playtime stats, see group leaderboards, and discover games
              played by everyone without a central server.
            </p>
          </div>
        ) : (
          <div className="space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div>
                <h2 className="text-xl font-semibold text-white">
                  {dashboard.group.name}
                </h2>
                {dashboard.group.description && (
                  <p className="mt-0.5 text-xs text-[#8e8e9c]">
                    {dashboard.group.description}
                  </p>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {dashboard.group.inviteCode && (
                  <button
                    type="button"
                    onClick={() => {
                      void navigator.clipboard?.writeText(
                        dashboard.group.inviteCode ?? ""
                      );
                      setNotice("Circle invite code copied.");
                    }}
                    className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs text-white hover:bg-[#22222c]"
                  >
                    <Copy className="h-3.5 w-3.5" />
                    Copy Invite
                  </button>
                )}
                <button
                  type="button"
                  onClick={() =>
                    void syncGamingCircle(dashboard.group.id).then(loadCircles)
                  }
                  className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 py-1.5 text-xs text-white hover:bg-[#22222c]"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  Sync Circle
                </button>
                <button
                  type="button"
                  onClick={() =>
                    void leaveGamingCircle(dashboard.group.id).then(loadCircles)
                  }
                  className="flex items-center gap-1.5 rounded-lg border border-rose-500/25 px-3 py-1.5 text-xs text-rose-300 hover:bg-rose-500/15"
                >
                  <LogOut className="h-3.5 w-3.5" />
                  Leave
                </button>
              </div>
            </div>

            {/* KPI Summary */}
            <div className="grid grid-cols-2 gap-3.5 lg:grid-cols-4">
              <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
                <div className="text-xs text-[#7c7c8a]">Members</div>
                <div className="tabular-nums mt-1.5 text-xl font-semibold text-white">
                  {dashboard.memberCount}
                </div>
              </div>
              <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
                <div className="text-xs text-[#7c7c8a]">
                  Combined Playtime
                </div>
                <div className="tabular-nums mt-1.5 text-xl font-semibold text-white">
                  {formatDuration(dashboard.combinedPlaytimeSeconds)}
                </div>
              </div>
              <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
                <div className="text-xs text-[#7c7c8a]">Weekly Combined</div>
                <div className="tabular-nums mt-1.5 text-xl font-semibold text-white">
                  {formatDuration(dashboard.combinedWeeklySeconds)}
                </div>
              </div>
              <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
                <div className="text-xs text-[#7c7c8a]">Monthly Combined</div>
                <div className="tabular-nums mt-1.5 text-xl font-semibold text-white">
                  {formatDuration(dashboard.combinedMonthlySeconds)}
                </div>
              </div>
            </div>

            {/* Member Rankings + Add Friend to Circle */}
            <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2 text-sm font-semibold text-white">
                  <Users className="h-4 w-4 text-[#e11d74]" />
                  Member Rankings
                </div>
                {eligibleFriends.length > 0 && (
                  <div className="flex items-center gap-2">
                    <select
                      value={inviteFriendId}
                      onChange={(e) => setInviteFriendId(e.target.value)}
                      className="rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1 text-xs text-white"
                    >
                      <option value="">Select friend to add...</option>
                      {eligibleFriends.map((f) => (
                        <option key={f.peerId} value={f.peerId}>
                          {f.displayName}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      disabled={!inviteFriendId}
                      onClick={() => void handleInviteFriend()}
                      className="flex items-center gap-1 rounded-lg bg-[#e11d74] px-3 py-1 text-xs font-medium text-white disabled:opacity-50"
                    >
                      <UserPlus className="h-3.5 w-3.5" />
                      Add
                    </button>
                  </div>
                )}
              </div>

              <div className="mt-3 divide-y divide-white/[0.05]">
                {dashboard.members.map((m, idx) => (
                  <div
                    key={m.member.peerId}
                    className="flex flex-wrap items-center justify-between gap-4 py-2.5 text-xs"
                  >
                    <div className="flex items-center gap-3">
                      <span className="tabular-nums w-5 text-[#6e6e7c]">
                        #{idx + 1}
                      </span>
                      <div>
                        <span className="font-medium text-white">
                          {m.member.displayName}
                        </span>
                        <span className="ml-2 rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] capitalize text-[#9a9aa6]">
                          {m.member.role}
                        </span>
                        {m.currentlyPlayingTitle && (
                          <span className="ml-2 text-[11px] text-emerald-400">
                            Playing {m.currentlyPlayingTitle}
                          </span>
                        )}
                      </div>
                    </div>
                    <div className="flex items-center gap-4 text-[#a1a1aa]">
                      <span className="tabular-nums">
                        {m.completedGamesCount} completed
                      </span>
                      <span className="tabular-nums font-semibold text-white">
                        {formatDuration(m.totalPlaytimeSeconds)}
                      </span>
                      {isOwner &&
                        m.member.peerId !== social.identity.peerId && (
                          <button
                            type="button"
                            onClick={() =>
                              void removeCircleMember(
                                dashboard.group.id,
                                m.member.peerId
                              ).then(loadCircles)
                            }
                            className="text-[#6e6e7c] hover:text-rose-400"
                            title="Remove member"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        )}
                    </div>
                  </div>
                ))}
              </div>
            </div>

            {/* Game Overlap & Games Played by Everyone */}
            <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
              <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
                <div className="flex items-center gap-2 text-sm font-semibold text-white">
                  <CheckCircle2 className="h-4 w-4 text-emerald-400" />
                  Played by Everyone (
                  {dashboard.gamesPlayedByEveryone.length})
                </div>
                <div className="mt-3 space-y-2">
                  {dashboard.gamesPlayedByEveryone.length === 0 ? (
                    <p className="text-xs text-[#6e6e7c]">
                      No single title is currently present across every
                      member&apos;s shared library.
                    </p>
                  ) : (
                    dashboard.gamesPlayedByEveryone.map((g) => (
                      <div
                        key={g.titleKey}
                        className="rounded-lg border border-emerald-500/20 bg-emerald-500/5 p-3 text-xs"
                      >
                        <div className="flex items-center justify-between font-medium text-white">
                          <span>{g.title}</span>
                          <span className="tabular-nums text-emerald-300">
                            {formatDuration(g.totalGroupSeconds)} combined
                          </span>
                        </div>
                        <div className="mt-1.5 flex flex-wrap gap-2 text-[11px] text-[#b4b4c0]">
                          {g.players.map((p) => (
                            <span key={p.peerId}>
                              {p.displayName}: {formatDuration(p.playtimeSeconds)}
                            </span>
                          ))}
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </div>

              <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
                <h3 className="text-sm font-semibold text-white">
                  Group Game Overlap & Popularity
                </h3>
                <div className="mt-3 max-h-72 space-y-2 overflow-y-auto">
                  {dashboard.mostPlayedGames.length === 0 ? (
                    <p className="text-xs text-[#6e6e7c]">
                      Sync with circle members to aggregate game overlap.
                    </p>
                  ) : (
                    dashboard.mostPlayedGames.map((g) => (
                      <div
                        key={g.titleKey}
                        className="rounded-lg border border-white/[0.05] bg-[#0e0e13] p-2.5 text-xs"
                      >
                        <div className="flex items-center justify-between">
                          <span className="font-medium text-white">
                            {g.title}
                          </span>
                          <span className="tabular-nums text-[11px] text-[#f472b6]">
                            {g.playerCount} player(s) ·{" "}
                            {formatDuration(g.totalGroupSeconds)}
                          </span>
                        </div>
                        <div className="mt-1 flex flex-wrap gap-2 text-[10px] text-[#7c7c8a]">
                          {g.players.map((p) => (
                            <span key={p.peerId}>
                              {p.displayName}: {formatDuration(p.playtimeSeconds)}
                            </span>
                          ))}
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
