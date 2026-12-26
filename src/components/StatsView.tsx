import {
  Award,
  Calendar,
  Clock,
  Flame,
  Gamepad2,
  TrendingUp,
  Trophy,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type {
  AnalyticsReport,
  DailyPlayPoint,
  LibrarySummaryStats,
} from "../types/companion";
import { formatDuration, getAnalyticsReport } from "../lib/api";

interface StatsViewProps {
  summary: LibrarySummaryStats;
  onSelectGame: (gameId: string) => void;
}

const RANGES = [
  { key: "this_week", label: "This week" },
  { key: "this_month", label: "This month" },
  { key: "last_30_days", label: "Last 30 days" },
  { key: "this_year", label: "This year" },
  { key: "all_time", label: "All time" },
  { key: "custom", label: "Custom" },
] as const;

export function StatsView({ summary, onSelectGame }: StatsViewProps) {
  const [rangeKey, setRangeKey] = useState<string>("this_month");
  const [customStart, setCustomStart] = useState("");
  const [customEnd, setCustomEnd] = useState("");
  const [report, setReport] = useState<AnalyticsReport | null>(null);
  const [hoveredPoint, setHoveredPoint] = useState<DailyPlayPoint | null>(null);
  const [rankingTab, setRankingTab] = useState<"time" | "avg" | "freq">("time");

  const loadReport = useCallback(async () => {
    const data = await getAnalyticsReport(
      rangeKey,
      rangeKey === "custom" && customStart ? customStart : undefined,
      rangeKey === "custom" && customEnd ? customEnd : undefined
    );
    setReport(data);
  }, [customEnd, customStart, rangeKey]);

  useEffect(() => {
    void loadReport();
  }, [loadReport]);

  const kpis = [
    {
      label: "Total Hours",
      value: formatDuration(report?.rangeTotalSeconds ?? 0),
      icon: Clock,
    },
    {
      label: "Games Played",
      value: String(report?.rangeGamesPlayed ?? 0),
      icon: Gamepad2,
    },
    {
      label: "Games Unplayed",
      value: String(summary.totalGamesUnplayed),
      icon: Gamepad2,
    },
    {
      label: "Most Played",
      value: report?.mostPlayedTitle ?? "—",
      icon: Trophy,
    },
    {
      label: "Play Sessions",
      value: String(report?.rangeSessions ?? 0),
      icon: TrendingUp,
    },
  ];

  const tiers = [
    {
      name: "Diamond",
      req: "100h+",
      count: report?.masteryTiers.diamond ?? 0,
      color: "text-cyan-400",
      border: "border-cyan-500/20",
    },
    {
      name: "Platinum",
      req: "50h – 100h",
      count: report?.masteryTiers.platinum ?? 0,
      color: "text-slate-200",
      border: "border-slate-400/20",
    },
    {
      name: "Gold",
      req: "25h – 50h",
      count: report?.masteryTiers.gold ?? 0,
      color: "text-amber-400",
      border: "border-amber-500/30",
    },
    {
      name: "Silver",
      req: "10h – 25h",
      count: report?.masteryTiers.silver ?? 0,
      color: "text-zinc-300",
      border: "border-zinc-400/20",
    },
    {
      name: "Bronze",
      req: "1h – 10h",
      count: report?.masteryTiers.bronze ?? 0,
      color: "text-orange-400",
      border: "border-orange-500/25",
    },
  ];

  const rankings =
    rankingTab === "avg"
      ? report?.topGamesByAvgSession ?? []
      : rankingTab === "freq"
        ? report?.topGamesByFrequency ?? []
        : report?.topGamesByTime ?? [];

  const xpPct = report
    ? Math.min(100, Math.round((report.xpIntoLevel / report.xpForNextLevel) * 100))
    : 0;

  return (
    <div className="h-full overflow-y-auto p-6">
      {/* Header matching Screenshot 2 */}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-3">
          <h1 className="text-xl font-semibold tracking-tight text-white">
            Library Stats
          </h1>
          <span className="rounded-md bg-[#e11d74]/20 px-2.5 py-1 text-[11px] font-medium text-[#f472b6]">
            Level {report?.level ?? 1}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1 rounded-xl border border-white/[0.06] bg-[#121218] p-1">
          {RANGES.map((r) => (
            <button
              key={r.key}
              type="button"
              onClick={() => setRangeKey(r.key)}
              className={`rounded-lg px-3 py-1 text-xs font-medium transition-colors ${
                rangeKey === r.key
                  ? "bg-[#e11d74] text-white"
                  : "text-[#8e8e9c] hover:text-white"
              }`}
            >
              {r.label}
            </button>
          ))}
        </div>
      </div>

      {rangeKey === "custom" && (
        <div className="mt-3 flex flex-wrap items-center gap-2 text-xs">
          <input
            type="date"
            value={customStart}
            onChange={(e) => setCustomStart(e.target.value)}
            className="rounded-lg border border-white/10 bg-[#14141a] px-2.5 py-1.5 text-white"
          />
          <span className="text-[#7c7c8a]">to</span>
          <input
            type="date"
            value={customEnd}
            onChange={(e) => setCustomEnd(e.target.value)}
            className="rounded-lg border border-white/10 bg-[#14141a] px-2.5 py-1.5 text-white"
          />
        </div>
      )}

      {/* 5 KPI Cards (Screenshot 2) */}
      <div className="mt-5 grid grid-cols-2 gap-3.5 lg:grid-cols-5">
        {kpis.map((kpi) => {
          const Icon = kpi.icon;
          return (
            <div
              key={kpi.label}
              className="flex items-center gap-3.5 rounded-xl border border-white/[0.07] bg-[#131319] px-4 py-3.5"
            >
              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg border border-[#e11d74]/25 bg-[#e11d74]/10 text-[#f472b6]">
                <Icon className="h-4 w-4" />
              </div>
              <div className="min-w-0">
                <div className="tabular-nums truncate text-base font-semibold text-white">
                  {kpi.value}
                </div>
                <div className="truncate text-[11px] text-[#7c7c8a]">
                  {kpi.label}
                </div>
              </div>
            </div>
          );
        })}
      </div>

      {/* Play Activity Spline Chart (Screenshot 2) */}
      <div className="mt-4 rounded-xl border border-white/[0.07] bg-[#131319] p-5">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-medium text-white">Play Activity</h2>
          {hoveredPoint ? (
            <span className="tabular-nums text-xs text-[#f472b6]">
              {hoveredPoint.date} · {formatDuration(hoveredPoint.seconds)} (
              {hoveredPoint.sessions} sessions)
            </span>
          ) : (
            <span className="text-[11px] text-[#6e6e7c]">
              Daily minutes across selected window
            </span>
          )}
        </div>

        <div className="mt-4">
          <SplineActivityChart
            points={report?.dailySeries ?? []}
            onHover={setHoveredPoint}
          />
        </div>
      </div>

      {/* Streaks + 90-Day Circular Dot Heatmap & Mastery Tiers (Screenshot 2) */}
      <div className="mt-4 grid grid-cols-1 gap-4 lg:grid-cols-2">
        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <h2 className="text-sm font-medium text-white">Streaks</h2>
          <div className="mt-3 grid grid-cols-3 gap-3">
            <div className="rounded-lg border border-white/[0.06] bg-[#101015] p-3">
              <div className="flex items-center gap-2">
                <Flame className="h-4 w-4 text-[#e11d74]" />
                <span className="tabular-nums text-lg font-semibold text-white">
                  {report?.streaks.currentStreakDays ?? 0}
                </span>
              </div>
              <div className="mt-0.5 text-[11px] text-[#7c7c8a]">
                Current Streak
              </div>
            </div>
            <div className="rounded-lg border border-white/[0.06] bg-[#101015] p-3">
              <div className="flex items-center gap-2">
                <Trophy className="h-4 w-4 text-[#f472b6]" />
                <span className="tabular-nums text-lg font-semibold text-white">
                  {report?.streaks.longestStreakDays ?? 0}
                </span>
              </div>
              <div className="mt-0.5 text-[11px] text-[#7c7c8a]">
                Longest Streak
              </div>
            </div>
            <div className="rounded-lg border border-white/[0.06] bg-[#101015] p-3">
              <div className="flex items-center gap-2">
                <Calendar className="h-4 w-4 text-[#9a9aa6]" />
                <span className="truncate text-xs font-medium text-white">
                  {report?.streaks.streakStartDate ?? "No active streak"}
                </span>
              </div>
              <div className="mt-1 text-[11px] text-[#7c7c8a]">
                Streak Started
              </div>
            </div>
          </div>

          <div className="mt-4">
            <div className="mb-2 flex items-center justify-between text-[11px] text-[#7c7c8a]">
              <span>Last 90 Days</span>
              <span className="flex items-center gap-1">
                Less
                <span className="h-2 w-2 rounded-full bg-white/[0.07]" />
                <span className="h-2 w-2 rounded-full bg-[#e11d74]/40" />
                <span className="h-2 w-2 rounded-full bg-[#e11d74]/70" />
                <span className="h-2 w-2 rounded-full bg-[#e11d74]" />
                More
              </span>
            </div>
            <div className="grid grid-cols-[repeat(18,minmax(0,1fr))] gap-1.5">
              {(report?.heatmap90Days ?? []).map((pt) => {
                const mins = pt.seconds / 60;
                const dotClass =
                  mins === 0
                    ? "bg-white/[0.06]"
                    : mins < 30
                      ? "bg-[#e11d74]/35"
                      : mins < 120
                        ? "bg-[#e11d74]/65"
                        : "bg-[#e11d74]";
                return (
                  <span
                    key={pt.date}
                    title={`${pt.date}: ${formatDuration(pt.seconds)}`}
                    className={`h-2.5 w-2.5 rounded-full transition-transform hover:scale-125 ${dotClass}`}
                  />
                );
              })}
            </div>
          </div>
        </div>

        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <h2 className="text-sm font-medium text-white">Mastery Tiers</h2>
          <div className="mt-3 grid grid-cols-5 gap-2.5">
            {tiers.map((tier) => (
              <div
                key={tier.name}
                className={`flex flex-col items-center rounded-lg border ${tier.border} bg-[#101015] px-2 py-4 text-center`}
              >
                <Award className={`h-5 w-5 ${tier.color}`} />
                <div className="mt-2 text-xs font-medium text-white">
                  {tier.name}
                </div>
                <div className="text-[10px] text-[#6e6e7c]">{tier.req}</div>
                <div className="tabular-nums mt-3 text-base font-semibold text-white">
                  {tier.count}
                </div>
                <div className="text-[10px] text-[#6e6e7c]">games</div>
              </div>
            ))}
          </div>
        </div>
      </div>

      {/* Game Rankings */}
      <div className="mt-4 rounded-xl border border-white/[0.07] bg-[#131319] p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-sm font-medium text-white">Game Rankings</h2>
          <div className="flex gap-1 rounded-lg border border-white/[0.06] bg-[#101015] p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setRankingTab("time")}
              className={`rounded-md px-2.5 py-1 ${
                rankingTab === "time"
                  ? "bg-[#22222c] text-white"
                  : "text-[#7c7c8a]"
              }`}
            >
              Most Played
            </button>
            <button
              type="button"
              onClick={() => setRankingTab("avg")}
              className={`rounded-md px-2.5 py-1 ${
                rankingTab === "avg"
                  ? "bg-[#22222c] text-white"
                  : "text-[#7c7c8a]"
              }`}
            >
              Longest Avg Session
            </button>
            <button
              type="button"
              onClick={() => setRankingTab("freq")}
              className={`rounded-md px-2.5 py-1 ${
                rankingTab === "freq"
                  ? "bg-[#22222c] text-white"
                  : "text-[#7c7c8a]"
              }`}
            >
              Most Frequent
            </button>
          </div>
        </div>

        {rankings.length === 0 ? (
          <p className="mt-4 text-xs text-[#7c7c8a]">
            Rankings will appear once sessions or adjustments are recorded.
          </p>
        ) : (
          <div className="mt-3 divide-y divide-white/[0.05]">
            {rankings.map((item, idx) => (
              <button
                key={item.gameId}
                type="button"
                onClick={() => onSelectGame(item.gameId)}
                className="flex w-full items-center justify-between py-2.5 text-left text-xs transition-colors hover:bg-white/[0.02]"
              >
                <div className="flex items-center gap-3">
                  <span className="tabular-nums w-5 text-[#6e6e7c]">
                    #{idx + 1}
                  </span>
                  <span className="font-medium text-white">{item.title}</span>
                </div>
                <div className="flex items-center gap-5 text-[#a1a1aa]">
                  <span className="tabular-nums">
                    {item.sessionCount} sessions
                  </span>
                  <span className="tabular-nums">
                    avg {formatDuration(item.averageSessionSeconds)}
                  </span>
                  <span className="tabular-nums font-semibold text-white">
                    {formatDuration(item.totalSeconds)}
                  </span>
                </div>
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Bottom XP & Level Strip (Screenshot 2) */}
      <div className="mt-4 rounded-xl border border-white/[0.07] bg-[#131319] p-4">
        <div className="flex items-center justify-between text-xs">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-full border-2 border-[#e11d74] text-xs font-bold text-white">
              {report?.level ?? 1}
            </div>
            <div>
              <div className="font-semibold text-white">
                Level {report?.level ?? 1}
              </div>
              <div className="tabular-nums text-[11px] text-[#7c7c8a]">
                {report?.xpIntoLevel ?? 0} / {report?.xpForNextLevel ?? 1500} XP
              </div>
            </div>
          </div>
          <div className="tabular-nums text-xs text-[#a1a1aa]">
            {(report?.xpTotal ?? 0).toLocaleString()} total XP
          </div>
        </div>
        <div className="mt-3 h-1.5 overflow-hidden rounded-full bg-white/[0.06]">
          <div
            className="h-full rounded-full bg-[#e11d74] transition-all"
            style={{ width: `${xpPct}%` }}
          />
        </div>
      </div>
    </div>
  );
}

function SplineActivityChart({
  points,
  onHover,
}: {
  points: DailyPlayPoint[];
  onHover: (pt: DailyPlayPoint | null) => void;
}) {
  if (points.length === 0) {
    return (
      <div className="flex h-44 items-center justify-center rounded-lg border border-dashed border-white/[0.06] bg-[#0f0f14] text-xs text-[#6e6e7c]">
        No data in selected range
      </div>
    );
  }

  const width = 920;
  const height = 180;
  const padX = 28;
  const padY = 18;
  const innerW = width - padX * 2;
  const innerH = height - padY * 2;

  const mins = points.map((p) => Math.round(p.seconds / 60));
  const maxVal = Math.max(60, ...mins);

  const coords = points.map((p, i) => {
    const x =
      points.length === 1
        ? padX + innerW / 2
        : padX + (i / (points.length - 1)) * innerW;
    const y = padY + innerH - (Math.round(p.seconds / 60) / maxVal) * innerH;
    return { x, y, pt: p };
  });

  // Smooth Catmull-Rom to cubic Bezier path
  let path = `M ${coords[0].x} ${coords[0].y}`;
  for (let i = 0; i < coords.length - 1; i++) {
    const p0 = coords[Math.max(0, i - 1)];
    const p1 = coords[i];
    const p2 = coords[i + 1];
    const p3 = coords[Math.min(coords.length - 1, i + 2)];
    const cp1x = p1.x + (p2.x - p0.x) / 6;
    const cp1y = p1.y + (p2.y - p0.y) / 6;
    const cp2x = p2.x - (p3.x - p1.x) / 6;
    const cp2y = p2.y - (p3.y - p1.y) / 6;
    path += ` C ${cp1x} ${cp1y}, ${cp2x} ${cp2y}, ${p2.x} ${p2.y}`;
  }

  const areaPath = `${path} L ${coords[coords.length - 1].x} ${padY + innerH} L ${coords[0].x} ${padY + innerH} Z`;

  return (
    <svg
      viewBox={`0 0 ${width} ${height + 24}`}
      className="h-48 w-full select-none"
      onMouseLeave={() => onHover(null)}
    >
      <defs>
        <linearGradient id="ugcSplineFill" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#e11d74" stopOpacity="0.28" />
          <stop offset="100%" stopColor="#e11d74" stopOpacity="0.0" />
        </linearGradient>
      </defs>

      {[0, 0.25, 0.5, 0.75, 1].map((t) => {
        const y = padY + innerH * t;
        const label = Math.round(maxVal * (1 - t));
        return (
          <g key={t}>
            <line
              x1={padX}
              y1={y}
              x2={width - padX}
              y2={y}
              stroke="rgba(255,255,255,0.06)"
              strokeWidth="1"
            />
            <text
              x={padX - 6}
              y={y + 3}
              textAnchor="end"
              fill="#6e6e7c"
              fontSize="9"
            >
              {label}m
            </text>
          </g>
        );
      })}

      <path d={areaPath} fill="url(#ugcSplineFill)" />
      <path
        d={path}
        fill="none"
        stroke="#e11d74"
        strokeWidth="2"
        strokeLinecap="round"
      />

      {coords.map((c, idx) => {
        const showLabel =
          idx === 0 ||
          idx === coords.length - 1 ||
          idx % Math.max(1, Math.floor(coords.length / 7)) === 0;
        return (
          <g key={c.pt.date}>
            {showLabel && (
              <text
                x={c.x}
                y={height + 14}
                textAnchor="middle"
                fill="#6e6e7c"
                fontSize="9"
              >
                {c.pt.date.slice(5)}
              </text>
            )}
            <circle
              cx={c.x}
              cy={c.y}
              r={c.pt.seconds > 0 ? 3.5 : 2}
              fill={c.pt.seconds > 0 ? "#f472b6" : "transparent"}
              className="cursor-pointer"
              onMouseEnter={() => onHover(c.pt)}
            />
          </g>
        );
      })}
    </svg>
  );
}
