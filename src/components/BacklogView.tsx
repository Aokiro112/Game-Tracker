import { Star } from "lucide-react";
import type { CompletionStatus, GameLibraryEntry } from "../types/companion";
import { formatDuration, formatSourceLabel } from "../lib/api";

interface BacklogViewProps {
  games: GameLibraryEntry[];
  onSelectGame: (gameId: string) => void;
}

const COLUMNS: { status: CompletionStatus; label: string; dot: string }[] = [
  { status: "playing", label: "Currently Playing", dot: "bg-amber-400" },
  { status: "backlog", label: "Backlog", dot: "bg-sky-400" },
  { status: "paused", label: "Paused", dot: "bg-zinc-400" },
  { status: "completed", label: "Completed", dot: "bg-emerald-400" },
  { status: "dropped", label: "Dropped", dot: "bg-rose-400" },
];

export function BacklogView({ games, onSelectGame }: BacklogViewProps) {
  return (
    <div className="flex h-full flex-col">
      <div className="border-b border-white/[0.06] px-6 py-4">
        <h1 className="text-xl font-semibold tracking-tight text-white">
          Backlog & Completion Planner
        </h1>
        <p className="mt-0.5 text-xs text-[#7c7c8a]">
          Click any game to update its completion status, personal rating, or
          playtime goal.
        </p>
      </div>

      <div className="flex-1 overflow-x-auto p-6">
        <div className="grid min-w-[900px] grid-cols-5 gap-4">
          {COLUMNS.map((col) => {
            const list = games.filter((g) => g.completionStatus === col.status);
            return (
              <div
                key={col.status}
                className="flex flex-col rounded-xl border border-white/[0.07] bg-[#121217] p-3"
              >
                <div className="mb-3 flex items-center justify-between px-1">
                  <div className="flex items-center gap-2 text-xs font-semibold text-white">
                    <span className={`h-2 w-2 rounded-full ${col.dot}`} />
                    {col.label}
                  </div>
                  <span className="tabular-nums text-[11px] text-[#6e6e7c]">
                    {list.length}
                  </span>
                </div>

                <div className="space-y-2">
                  {list.length === 0 ? (
                    <div className="rounded-lg border border-dashed border-white/[0.05] p-4 text-center text-[11px] text-[#6e6e7c]">
                      Empty
                    </div>
                  ) : (
                    list.map((g) => (
                      <button
                        key={g.id}
                        type="button"
                        onClick={() => onSelectGame(g.id)}
                        className="w-full rounded-lg border border-white/[0.06] bg-[#16161d] p-3 text-left transition-colors hover:border-white/20"
                      >
                        <div className="flex items-start justify-between gap-2">
                          <span className="truncate text-xs font-medium text-white">
                            {g.title}
                          </span>
                          {g.isFavorite && (
                            <Star className="h-3 w-3 shrink-0 fill-current text-amber-400" />
                          )}
                        </div>
                        <div className="mt-1.5 flex items-center justify-between text-[11px] text-[#7c7c8a]">
                          <span>{formatSourceLabel(g.primarySource)}</span>
                          <span className="tabular-nums">
                            {formatDuration(g.totalPlaytimeSeconds)}
                          </span>
                        </div>
                      </button>
                    ))
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
