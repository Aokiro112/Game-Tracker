import { useState } from "react";
import type { GameLibraryEntry, PlaySession } from "../types/companion";
import {
  discardSession,
  formatDateShort,
  formatDuration,
  formatSourceLabel,
  updateSessionDuration,
} from "../lib/api";

interface ActivityViewProps {
  sessions: PlaySession[];
  games: GameLibraryEntry[];
  onSelectGame: (gameId: string) => void;
  onChanged: () => Promise<void>;
}

export function ActivityView({
  sessions,
  games,
  onSelectGame,
  onChanged,
}: ActivityViewProps) {
  const [visibleCount, setVisibleCount] = useState(40);
  const gameMap = new Map(games.map((g) => [g.id, g]));
  const visibleSessions = sessions.slice(0, visibleCount);

  return (
    <div className="h-full overflow-y-auto p-6">
      <h1 className="text-xl font-semibold tracking-tight text-white">
        Activity History
      </h1>
      <p className="mt-1 text-xs text-[#7c7c8a]">
        All tracked and recovered gaming sessions recorded in UTC.
      </p>

      <div className="mt-5 rounded-xl border border-white/[0.07] bg-[#131319] p-5">
        {sessions.length === 0 ? (
          <p className="text-xs text-[#7c7c8a]">
            No play sessions recorded yet. Launch any registered game to record
            your first session automatically.
          </p>
        ) : (
          <div className="divide-y divide-white/[0.05]">
            {visibleSessions.map((s) => {
              const game = gameMap.get(s.gameId);
              return (
                <div
                  key={s.id}
                  className="flex flex-wrap items-center justify-between gap-4 py-3 text-xs"
                >
                  <div className="min-w-0">
                    <button
                      type="button"
                      onClick={() => onSelectGame(s.gameId)}
                      className="font-medium text-white hover:text-[#f472b6]"
                    >
                      {game?.title ?? "Registered Game"}
                    </button>
                    <div className="mt-0.5 text-[11px] text-[#7c7c8a]">
                      {formatDateShort(s.startedAtUtc)} ·{" "}
                      {new Date(s.startedAtUtc).toLocaleTimeString()} ·{" "}
                      {formatSourceLabel(s.installationSource)} ·{" "}
                      {s.detectionMethod}
                    </div>
                  </div>

                  <div className="flex items-center gap-3">
                    <span
                      className={`rounded-full px-2 py-0.5 text-[10px] font-medium capitalize ${
                        s.status === "active"
                          ? "bg-emerald-500/15 text-emerald-400"
                          : s.status === "recovered"
                            ? "bg-amber-500/15 text-amber-300"
                            : "bg-white/[0.06] text-[#a1a1aa]"
                      }`}
                    >
                      {s.status}
                    </span>
                    <span className="tabular-nums font-semibold text-white">
                      {formatDuration(s.activeDurationSeconds)}
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        const mins = Math.round(s.activeDurationSeconds / 60);
                        const next = window.prompt(
                          "Update active duration (minutes):",
                          String(mins)
                        );
                        if (next !== null && !Number.isNaN(Number(next))) {
                          void updateSessionDuration(
                            s.id,
                            Math.max(0, Math.round(Number(next) * 60))
                          ).then(onChanged);
                        }
                      }}
                      className="rounded border border-white/10 px-2 py-0.5 text-[11px] text-[#a1a1aa] hover:text-white"
                    >
                      Edit
                    </button>
                    <button
                      type="button"
                      onClick={() => void discardSession(s.id).then(onChanged)}
                      className="rounded border border-rose-500/20 px-2 py-0.5 text-[11px] text-rose-300 hover:bg-rose-500/15"
                    >
                      Discard
                    </button>
                  </div>
                </div>
              );
            })}
            {visibleCount < sessions.length && (
              <div className="pt-3 text-center">
                <button
                  type="button"
                  onClick={() => setVisibleCount((c) => c + 40)}
                  className="rounded-lg border border-white/10 bg-[#1a1a22] px-4 py-1.5 text-xs text-white hover:bg-[#22222c]"
                >
                  Load more ({sessions.length - visibleCount} remaining)
                </button>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
