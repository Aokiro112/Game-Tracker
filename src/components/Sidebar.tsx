import {
  Activity,
  BarChart3,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  FolderPlus,
  Gamepad2,
  Layers,
  LayoutGrid,
  Library,
  ListChecks,
  Pause,
  Play,
  Plus,
  Settings,
  Shuffle,
  Trash2,
  User,
  Users,
} from "lucide-react";
import { useState } from "react";
import type {
  Collection,
  CompletionStatus,
  GameLibraryEntry,
  InstallSource,
  LocalProfile,
  PlatformCapabilities,
  TrackerStatusSnapshot,
} from "../types/companion";
import { assetUrl, formatLiveClock, formatSourceLabel } from "../lib/api";

export type NavTab =
  | "dashboard"
  | "library"
  | "stats"
  | "activity"
  | "backlog"
  | "friends"
  | "circles"
  | "profile"
  | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  games: GameLibraryEntry[];
  collections: Collection[];
  profile: LocalProfile;
  platform: PlatformCapabilities;
  tracker: TrackerStatusSnapshot;
  level: number;
  xpTotal: number;
  selectedSource: InstallSource | "all";
  onSelectSource: (source: InstallSource | "all") => void;
  selectedStatus: CompletionStatus | "all" | "favorites";
  onSelectStatus: (status: CompletionStatus | "all" | "favorites") => void;
  selectedCollectionId: string | null;
  onSelectCollectionId: (id: string | null) => void;
  onCreateCollection: (name: string) => Promise<void>;
  onDeleteCollection: (id: string) => Promise<void>;
  onRandomGame: () => void;
  onToggleGlobalPause: () => Promise<void>;
  collapsed: boolean;
  onToggleCollapse: () => void;
}

const SOURCES: InstallSource[] = [
  "steam",
  "manual",
  "epic",
  "gog",
  "heroic",
  "lutris",
  "emulator",
];

const STATUSES: { id: CompletionStatus; label: string; dot: string }[] = [
  { id: "playing", label: "Playing", dot: "bg-amber-400" },
  { id: "backlog", label: "Backlog", dot: "bg-sky-400" },
  { id: "completed", label: "Completed", dot: "bg-emerald-400" },
  { id: "paused", label: "Paused", dot: "bg-zinc-400" },
  { id: "dropped", label: "Dropped", dot: "bg-rose-400" },
  { id: "unplayed", label: "Unplayed", dot: "bg-zinc-600" },
];

export function Sidebar({
  activeTab,
  onSelectTab,
  games,
  collections,
  profile,
  platform,
  tracker,
  level,
  xpTotal,
  selectedSource,
  onSelectSource,
  selectedStatus,
  onSelectStatus,
  selectedCollectionId,
  onSelectCollectionId,
  onCreateCollection,
  onDeleteCollection,
  onRandomGame,
  onToggleGlobalPause,
  collapsed,
  onToggleCollapse,
}: SidebarProps) {
  const [collectionsOpen, setCollectionsOpen] = useState(true);
  const [statusOpen, setStatusOpen] = useState(false);
  const [sourcesOpen, setSourcesOpen] = useState(true);
  const [creatingCollection, setCreatingCollection] = useState(false);
  const [newCollectionName, setNewCollectionName] = useState("");

  const navItems: { id: NavTab; label: string; icon: typeof Library }[] = [
    { id: "dashboard", label: "Dashboard", icon: LayoutGrid },
    { id: "library", label: "Library", icon: Library },
    { id: "stats", label: "Statistics", icon: BarChart3 },
    { id: "activity", label: "Activity", icon: Activity },
    { id: "backlog", label: "Backlog", icon: ListChecks },
    { id: "friends", label: "Friends", icon: Users },
    { id: "circles", label: "Gaming Circles", icon: Layers },
    { id: "profile", label: "Profile", icon: User },
  ];

  const sourceCount = (src: InstallSource) =>
    games.filter((g) => g.primarySource === src).length;

  const statusCount = (st: CompletionStatus) =>
    games.filter((g) => g.completionStatus === st).length;

  async function handleCollectionSubmit(e: React.FormEvent) {
    e.preventDefault();
    const trimmed = newCollectionName.trim();
    if (!trimmed) return;
    await onCreateCollection(trimmed);
    setNewCollectionName("");
    setCreatingCollection(false);
  }

  const avatarSrc = assetUrl(profile.avatarPath);
  const primaryActive = tracker.activeSessions[0];

  return (
    <aside
      className={`flex h-screen shrink-0 flex-col border-r border-white/[0.065] bg-[#101015] transition-all duration-200 ${
        collapsed ? "w-16" : "w-60"
      }`}
    >
      {/* Profile Identity Header (Screenshot 2 style) */}
      <button
        type="button"
        onClick={() => onSelectTab("profile")}
        className="flex items-center gap-3 border-b border-white/[0.06] px-3.5 py-3 text-left transition-colors hover:bg-white/[0.03]"
      >
        {avatarSrc ? (
          <img
            src={avatarSrc}
            alt={profile.displayName}
            className="h-8 w-8 shrink-0 rounded-lg border border-white/10 object-cover"
          />
        ) : (
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-[#e11d74]/40 bg-[#1a141d] text-xs font-semibold text-white">
            {level}
          </div>
        )}
        {!collapsed && (
          <div className="min-w-0 flex-1">
            <div className="truncate text-sm font-medium text-white">
              {profile.displayName}
            </div>
            <div className="tabular-nums text-[11px] text-[#7c7c8a]">
              Level {level} · {xpTotal.toLocaleString()} XP
            </div>
          </div>
        )}
      </button>

      {/* Scrollable Navigation */}
      <div className="flex-1 overflow-y-auto px-2.5 py-3">
        <nav className="space-y-0.5">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelectTab(item.id)}
                className={`flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-left text-[13px] font-medium transition-colors ${
                  active
                    ? "bg-[#1c1c24] text-white"
                    : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
                }`}
              >
                <Icon className="h-4 w-4 shrink-0" />
                {!collapsed && <span className="truncate">{item.label}</span>}
              </button>
            );
          })}

          {games.length > 0 && (
            <button
              type="button"
              onClick={onRandomGame}
              className="flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-left text-[13px] font-medium text-[#9a9aa6] transition-colors hover:bg-white/[0.04] hover:text-white"
            >
              <Shuffle className="h-4 w-4 shrink-0" />
              {!collapsed && <span className="truncate">Random</span>}
            </button>
          )}
        </nav>

        {!collapsed && (
          <>
            {/* COLLECTIONS */}
            <div className="mt-5">
              <button
                type="button"
                onClick={() => setCollectionsOpen((v) => !v)}
                className="flex w-full items-center justify-between px-2.5 py-1.5 text-[11px] font-semibold tracking-wider text-[#6e6e7c] uppercase hover:text-[#a1a1aa]"
              >
                <span>Collections</span>
                <ChevronDown
                  className={`h-3.5 w-3.5 transition-transform ${
                    collectionsOpen ? "" : "-rotate-90"
                  }`}
                />
              </button>

              {collectionsOpen && (
                <div className="mt-1 space-y-0.5">
                  <button
                    type="button"
                    onClick={() => {
                      onSelectTab("library");
                      onSelectStatus("all");
                      onSelectSource("all");
                      onSelectCollectionId(null);
                    }}
                    className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition-colors ${
                      activeTab === "library" &&
                      selectedStatus === "all" &&
                      selectedSource === "all" &&
                      !selectedCollectionId
                        ? "bg-[#1c1c24] font-medium text-white"
                        : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
                    }`}
                  >
                    <span className="flex items-center gap-2.5">
                      <Gamepad2 className="h-3.5 w-3.5" />
                      All Games
                    </span>
                    <span className="tabular-nums text-xs text-[#6e6e7c]">
                      {games.length}
                    </span>
                  </button>

                  <button
                    type="button"
                    onClick={() => {
                      onSelectTab("library");
                      onSelectCollectionId(null);
                      onSelectStatus(
                        selectedStatus === "favorites" ? "all" : "favorites"
                      );
                    }}
                    className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition-colors ${
                      activeTab === "library" && selectedStatus === "favorites"
                        ? "bg-[#1c1c24] font-medium text-white"
                        : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
                    }`}
                  >
                    <span>Favourites</span>
                    <span className="tabular-nums text-xs text-[#6e6e7c]">
                      {games.filter((g) => g.isFavorite).length}
                    </span>
                  </button>

                  {collections.map((c) => {
                    const active =
                      activeTab === "library" && selectedCollectionId === c.id;
                    return (
                      <div
                        key={c.id}
                        className={`group flex items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition-colors ${
                          active
                            ? "bg-[#1c1c24] font-medium text-white"
                            : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
                        }`}
                      >
                        <button
                          type="button"
                          onClick={() => {
                            onSelectTab("library");
                            onSelectCollectionId(active ? null : c.id);
                          }}
                          className="min-w-0 flex-1 truncate text-left"
                        >
                          {c.name}
                        </button>
                        <div className="flex items-center gap-1.5">
                          <span className="tabular-nums text-xs text-[#6e6e7c]">
                            {c.gameCount}
                          </span>
                          <button
                            type="button"
                            onClick={() => void onDeleteCollection(c.id)}
                            title="Delete collection"
                            className="hidden text-[#6e6e7c] hover:text-rose-400 group-hover:inline-flex"
                          >
                            <Trash2 className="h-3 w-3" />
                          </button>
                        </div>
                      </div>
                    );
                  })}

                  {creatingCollection ? (
                    <form
                      onSubmit={handleCollectionSubmit}
                      className="px-1.5 pt-1"
                    >
                      <input
                        autoFocus
                        type="text"
                        value={newCollectionName}
                        onChange={(e) => setNewCollectionName(e.target.value)}
                        onBlur={() => {
                          if (!newCollectionName.trim())
                            setCreatingCollection(false);
                        }}
                        placeholder="Collection name..."
                        className="w-full rounded-md border border-white/15 bg-[#181820] px-2.5 py-1 text-xs text-white outline-none focus:border-[#e11d74]"
                      />
                    </form>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setCreatingCollection(true)}
                      className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-[13px] text-[#7c7c8a] transition-colors hover:bg-white/[0.04] hover:text-white"
                    >
                      <Plus className="h-3.5 w-3.5" />
                      <span>New Collection</span>
                    </button>
                  )}
                </div>
              )}
            </div>

            {/* STATUS */}
            <div className="mt-4">
              <button
                type="button"
                onClick={() => setStatusOpen((v) => !v)}
                className="flex w-full items-center justify-between px-2.5 py-1.5 text-[11px] font-semibold tracking-wider text-[#6e6e7c] uppercase hover:text-[#a1a1aa]"
              >
                <span>Status</span>
                <ChevronDown
                  className={`h-3.5 w-3.5 transition-transform ${
                    statusOpen ? "" : "-rotate-90"
                  }`}
                />
              </button>
              {statusOpen && (
                <div className="mt-1 space-y-0.5">
                  {STATUSES.map((st) => {
                    const active =
                      activeTab === "library" && selectedStatus === st.id;
                    return (
                      <button
                        key={st.id}
                        type="button"
                        onClick={() => {
                          onSelectTab("library");
                          onSelectStatus(active ? "all" : st.id);
                        }}
                        className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition-colors ${
                          active
                            ? "bg-[#1c1c24] font-medium text-white"
                            : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
                        }`}
                      >
                        <span className="flex items-center gap-2.5">
                          <span className={`h-1.5 w-1.5 rounded-full ${st.dot}`} />
                          {st.label}
                        </span>
                        <span className="tabular-nums text-xs text-[#6e6e7c]">
                          {statusCount(st.id)}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            {/* SOURCES */}
            <div className="mt-4">
              <button
                type="button"
                onClick={() => setSourcesOpen((v) => !v)}
                className="flex w-full items-center justify-between px-2.5 py-1.5 text-[11px] font-semibold tracking-wider text-[#6e6e7c] uppercase hover:text-[#a1a1aa]"
              >
                <span>Sources</span>
                <ChevronDown
                  className={`h-3.5 w-3.5 transition-transform ${
                    sourcesOpen ? "" : "-rotate-90"
                  }`}
                />
              </button>
              {sourcesOpen && (
                <div className="mt-1 space-y-0.5">
                  {SOURCES.map((src) => {
                    const count = sourceCount(src);
                    const active =
                      activeTab === "library" && selectedSource === src;
                    return (
                      <button
                        key={src}
                        type="button"
                        onClick={() => {
                          onSelectTab("library");
                          onSelectSource(active ? "all" : src);
                        }}
                        className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition-colors ${
                          active
                            ? "bg-[#1c1c24] font-medium text-white"
                            : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
                        }`}
                      >
                        <span className="flex items-center gap-2.5">
                          <FolderPlus className="h-3.5 w-3.5 text-[#6e6e7c]" />
                          {formatSourceLabel(src)}
                        </span>
                        <span className="tabular-nums text-xs text-[#6e6e7c]">
                          {count}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          </>
        )}
      </div>

      {/* Bottom Live Tracker + Settings */}
      <div className="border-t border-white/[0.06] p-2.5">
        {!collapsed && (
          <div className="mb-2 rounded-lg border border-white/[0.06] bg-[#14141b] px-2.5 py-2 text-[11px]">
            <div className="flex items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-1.5">
                <span
                  className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                    primaryActive
                      ? "animate-pulse bg-emerald-400"
                      : tracker.globallyPaused || !tracker.trackingEnabled
                        ? "bg-amber-400"
                        : "bg-emerald-500/70"
                  }`}
                />
                <span className="truncate font-medium text-[#d4d4dc]">
                  {primaryActive
                    ? primaryActive.gameTitle
                    : tracker.globallyPaused
                      ? "Tracking Paused"
                      : tracker.trackingEnabled
                        ? `${platform.os.toUpperCase()} · Watching`
                        : "Tracking Disabled"}
                </span>
              </div>
              <button
                type="button"
                onClick={() => void onToggleGlobalPause()}
                title={
                  tracker.globallyPaused
                    ? "Resume background tracking"
                    : "Pause background tracking"
                }
                className="rounded p-1 text-[#9a9aa6] hover:bg-white/[0.06] hover:text-white"
              >
                {tracker.globallyPaused ? (
                  <Play className="h-3 w-3" />
                ) : (
                  <Pause className="h-3 w-3" />
                )}
              </button>
            </div>
            {primaryActive && (
              <div className="tabular-nums mt-1 text-[10px] font-medium text-emerald-400">
                Session {formatLiveClock(primaryActive.activeDurationSeconds)} (
                {primaryActive.trackedPidCount} proc)
              </div>
            )}
          </div>
        )}

        <button
          type="button"
          onClick={() => onSelectTab("settings")}
          className={`flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-[13px] font-medium transition-colors ${
            activeTab === "settings"
              ? "bg-[#1c1c24] text-white"
              : "text-[#9a9aa6] hover:bg-white/[0.04] hover:text-white"
          }`}
        >
          <Settings className="h-4 w-4 shrink-0" />
          {!collapsed && <span>Settings</span>}
        </button>

        <button
          type="button"
          onClick={onToggleCollapse}
          title={collapsed ? "Expand sidebar" : "Collapse sidebar"}
          className="mt-1 flex w-full items-center justify-center rounded-lg py-1.5 text-[#6e6e7c] transition-colors hover:bg-white/[0.04] hover:text-white"
        >
          {collapsed ? (
            <ChevronRight className="h-4 w-4" />
          ) : (
            <ChevronLeft className="h-4 w-4" />
          )}
        </button>
      </div>
    </aside>
  );
}
