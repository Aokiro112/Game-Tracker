import {
  Clock,
  Cpu,
  Gamepad2,
  Pause,
  Play,
  Plus,
  ShieldCheck,
  Star,
} from "lucide-react";
import type {
  GameLibraryEntry,
  LibrarySummaryStats,
  PlatformCapabilities,
  PlaySession,
  TrackerStatusSnapshot,
} from "../types/companion";
import {
  assetUrl,
  formatDateShort,
  formatDuration,
  formatLiveClock,
  formatSourceLabel,
} from "../lib/api";

interface DashboardViewProps {
  summary: LibrarySummaryStats;
  tracker: TrackerStatusSnapshot;
  games: GameLibraryEntry[];
  recentSessions: PlaySession[];
  platform: PlatformCapabilities;
  recoveredOnBoot: number;
  onOpenRegisterModal: () => void;
  onNavigateLibrary: () => void;
  onSelectGame: (gameId: string) => void;
  onToggleGlobalPause: () => Promise<void>;
}

export function DashboardView({
  summary,
  tracker,
  games,
  recentSessions,
  platform,
  recoveredOnBoot,
  onOpenRegisterModal,
  onNavigateLibrary,
  onSelectGame,
  onToggleGlobalPause,
}: DashboardViewProps) {
  const mostPlayed = [...games]
    .sort((a, b) => b.totalPlaytimeSeconds - a.totalPlaytimeSeconds)
    .slice(0, 4);
  const favorites = games.filter((g) => g.isFavorite).slice(0, 4);
  const titleById = new Map(games.map((g) => [g.id, g.title]));

  return (
    <div className="h-full overflow-y-auto p-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-white">
            Gaming Dashboard
          </h1>
          <p className="mt-0.5 text-xs text-[#7c7c8a]">
            Real-time local companion across all installed launchers and
            standalone executables.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => void onToggleGlobalPause()}
            className="flex h-8 items-center gap-1.5 rounded-lg border border-white/10 bg-[#181820] px-3 text-xs font-medium text-white hover:bg-[#22222c]"
          >
            {tracker.globallyPaused ? (
              <>
                <Play className="h-3.5 w-3.5 text-emerald-400" />
                Resume Tracking
              </>
            ) : (
              <>
                <Pause className="h-3.5 w-3.5 text-amber-400" />
                Pause Tracking
              </>
            )}
          </button>

          <button
            type="button"
            onClick={onOpenRegisterModal}
            className="flex h-8 items-center gap-1.5 rounded-lg bg-[#e11d74] px-3.5 text-xs font-medium text-white transition-opacity hover:opacity-90"
          >
            <Plus className="h-3.5 w-3.5" />
            Add Game
          </button>
        </div>
      </div>

      {recoveredOnBoot > 0 && (
        <div className="mt-4 flex items-center gap-2.5 rounded-xl border border-amber-500/25 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200">
          <ShieldCheck className="h-4 w-4 shrink-0 text-amber-400" />
          <span>
            Recovered {recoveredOnBoot} interrupted session(s) from last
            heartbeat on startup without counting downtime.
          </span>
        </div>
      )}

      {/* Top KPI Row */}
      <div className="mt-5 grid grid-cols-2 gap-3.5 lg:grid-cols-5">
        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
          <div className="flex items-center justify-between text-xs text-[#7c7c8a]">
            <span>Lifetime Playtime</span>
            <Clock className="h-4 w-4 text-[#e11d74]" />
          </div>
          <div className="tabular-nums mt-2 text-2xl font-semibold text-white">
            {formatDuration(summary.totalPlaytimeSeconds)}
          </div>
        </div>

        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
          <div className="flex items-center justify-between text-xs text-[#7c7c8a]">
            <span>This Week</span>
            <Clock className="h-4 w-4 text-[#9a9aa6]" />
          </div>
          <div className="tabular-nums mt-2 text-2xl font-semibold text-white">
            {formatDuration(summary.weeklyPlaytimeSeconds)}
          </div>
        </div>

        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
          <div className="flex items-center justify-between text-xs text-[#7c7c8a]">
            <span>This Month</span>
            <Clock className="h-4 w-4 text-[#9a9aa6]" />
          </div>
          <div className="tabular-nums mt-2 text-2xl font-semibold text-white">
            {formatDuration(summary.monthlyPlaytimeSeconds)}
          </div>
        </div>

        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
          <div className="flex items-center justify-between text-xs text-[#7c7c8a]">
            <span>Games Played</span>
            <Gamepad2 className="h-4 w-4 text-emerald-400" />
          </div>
          <div className="tabular-nums mt-2 text-2xl font-semibold text-white">
            {summary.totalGamesPlayed}{" "}
            <span className="text-sm font-normal text-[#6e6e7c]">
              / {summary.totalGames}
            </span>
          </div>
        </div>

        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
          <div className="flex items-center justify-between text-xs text-[#7c7c8a]">
            <span>Average Session</span>
            <Cpu className="h-4 w-4 text-emerald-400" />
          </div>
          <div className="tabular-nums mt-2 text-2xl font-semibold text-white">
            {formatDuration(summary.averageSessionSeconds)}
          </div>
        </div>
      </div>

      {/* Currently Playing Live Panel & Most Played */}
      <div className="mt-4 grid grid-cols-1 gap-4 lg:grid-cols-2">
        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-medium text-white">
              Currently Running
            </h2>
            <span className="rounded-full bg-white/[0.06] px-2.5 py-0.5 text-[11px] text-[#b4b4c0]">
              {tracker.activeSessions.length} active · {platform.os}
            </span>
          </div>

          {tracker.activeSessions.length === 0 ? (
            <div className="mt-4 rounded-lg border border-dashed border-white/[0.06] bg-[#0f0f14] p-6 text-center">
              <p className="text-xs text-[#9a9aa6]">
                {tracker.globallyPaused
                  ? "Automatic game detection is currently paused."
                  : "Waiting for a registered game process to launch."}
              </p>
              <p className="mt-1 text-[11px] text-[#6e6e7c]">
                Launch any registered game via Steam or directly—tracking
                starts automatically.
              </p>
            </div>
          ) : (
            <div className="mt-3 space-y-2.5">
              {tracker.activeSessions.map((s) => (
                <button
                  key={s.sessionId}
                  type="button"
                  onClick={() => onSelectGame(s.gameId)}
                  className="flex w-full items-center justify-between rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3.5 text-left transition-colors hover:bg-emerald-500/15"
                >
                  <div>
                    <div className="flex items-center gap-2">
                      <span className="h-2 w-2 animate-pulse rounded-full bg-emerald-400" />
                      <span className="text-sm font-semibold text-white">
                        {s.gameTitle}
                      </span>
                    </div>
                    <div className="mt-1 text-[11px] text-emerald-200/80">
                      {formatSourceLabel(s.installationSource)} ·{" "}
                      {s.trackedPidCount} tracked process(es) · {s.status}
                    </div>
                  </div>
                  <div className="tabular-nums text-lg font-bold text-white">
                    {formatLiveClock(s.activeDurationSeconds)}
                  </div>
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-medium text-white">Most Played</h2>
            <button
              type="button"
              onClick={onNavigateLibrary}
              className="text-xs font-medium text-[#f472b6] hover:underline"
            >
              View Library
            </button>
          </div>

          {mostPlayed.length === 0 ? (
            <div className="mt-4 rounded-lg border border-dashed border-white/[0.06] bg-[#0f0f14] p-6 text-center">
              <p className="text-xs text-[#9a9aa6]">No games registered yet.</p>
            </div>
          ) : (
            <div className="mt-3 space-y-2">
              {mostPlayed.map((g) => {
                const cover = assetUrl(g.coverPath);
                return (
                  <button
                    key={g.id}
                    type="button"
                    onClick={() => onSelectGame(g.id)}
                    className="flex w-full items-center justify-between rounded-lg border border-white/[0.05] bg-[#101015] px-3 py-2 text-left hover:border-white/15"
                  >
                    <div className="flex min-w-0 items-center gap-3">
                      <div className="h-9 w-7 shrink-0 overflow-hidden rounded bg-[#1a1a22]">
                        {cover ? (
                          <img
                            src={cover}
                            alt={g.title}
                            className="h-full w-full object-cover"
                          />
                        ) : null}
                      </div>
                      <div className="min-w-0">
                        <div className="truncate text-xs font-medium text-white">
                          {g.title}
                        </div>
                        <div className="text-[11px] text-[#6e6e7c]">
                          {formatSourceLabel(g.primarySource)} ·{" "}
                          {g.sessionCount} sessions
                        </div>
                      </div>
                    </div>
                    <div className="tabular-nums text-xs font-semibold text-[#e4e4ec]">
                      {formatDuration(g.totalPlaytimeSeconds)}
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {/* Favourites & Recent Activity */}
      <div className="mt-4 grid grid-cols-1 gap-4 lg:grid-cols-2">
        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <h2 className="flex items-center gap-2 text-sm font-medium text-white">
            <Star className="h-4 w-4 text-amber-400" />
            Favourite Games
          </h2>
          {favorites.length === 0 ? (
            <p className="mt-3 text-xs text-[#7c7c8a]">
              Pin games as favourites inside their Game Profile to see them here.
            </p>
          ) : (
            <div className="mt-3 space-y-2">
              {favorites.map((g) => (
                <button
                  key={g.id}
                  type="button"
                  onClick={() => onSelectGame(g.id)}
                  className="flex w-full items-center justify-between rounded-lg border border-white/[0.05] bg-[#101015] px-3 py-2 text-left text-xs hover:border-white/15"
                >
                  <span className="font-medium text-white">{g.title}</span>
                  <span className="tabular-nums text-[#a1a1aa]">
                    {formatDuration(g.totalPlaytimeSeconds)}
                  </span>
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <h2 className="text-sm font-medium text-white">Recent Activity</h2>
          {recentSessions.length === 0 ? (
            <p className="mt-3 text-xs text-[#7c7c8a]">
              No play sessions recorded yet.
            </p>
          ) : (
            <div className="mt-3 divide-y divide-white/[0.05]">
              {recentSessions.slice(0, 5).map((s) => (
                <div
                  key={s.id}
                  className="flex items-center justify-between py-2 text-xs"
                >
                  <div className="min-w-0">
                    <div className="truncate font-medium text-white">
                      {titleById.get(s.gameId) ?? "Game"}
                    </div>
                    <div className="text-[11px] text-[#6e6e7c]">
                      {formatDateShort(s.startedAtUtc)} · {s.status}
                    </div>
                  </div>
                  <span className="tabular-nums font-medium text-white">
                    {formatDuration(s.activeDurationSeconds)}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
