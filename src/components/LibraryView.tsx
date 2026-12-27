import {
  Gamepad2,
  ImageDown,
  LayoutGrid,
  List,
  Play,
  Plus,
  RefreshCw,
  Search,
  Star,
} from "lucide-react";
import { useMemo, useState } from "react";
import type {
  Collection,
  CompletionStatus,
  GameLibraryEntry,
  InstallSource,
  LibrarySyncReport,
} from "../types/companion";
import { assetThumbUrl, formatDuration, formatSourceLabel } from "../lib/api";

interface LibraryViewProps {
  games: GameLibraryEntry[];
  collections: Collection[];
  selectedSource: InstallSource | "all";
  selectedStatus: CompletionStatus | "all" | "favorites";
  selectedCollectionId: string | null;
  onOpenRegisterModal: () => void;
  onSelectGame: (gameId: string) => void;
  onToggleFavorite: (gameId: string, nextValue: boolean) => Promise<void>;
  onSyncLibrary: () => Promise<LibrarySyncReport>;
  onFetchMissingArtwork: () => Promise<number>;
}

type ViewMode = "poster" | "cards";
type SortField = "title" | "playtime" | "last_played" | "rating";

export function LibraryView({
  games,
  collections,
  selectedSource,
  selectedStatus,
  selectedCollectionId,
  onOpenRegisterModal,
  onSelectGame,
  onToggleFavorite,
  onSyncLibrary,
  onFetchMissingArtwork,
}: LibraryViewProps) {
  const [viewMode, setViewMode] = useState<ViewMode>("poster");
  const [sortBy, setSortBy] = useState<SortField>("title");
  const [search, setSearch] = useState("");
  const [visibleCount, setVisibleCount] = useState(60);
  const [syncing, setSyncing] = useState(false);
  const [fetchingArt, setFetchingArt] = useState(false);
  const [syncNote, setSyncNote] = useState<string | null>(null);

  const filteredGames = useMemo(() => {
    const q = search.trim().toLowerCase();
    return games
      .filter((g) => {
        if (selectedSource !== "all" && g.primarySource !== selectedSource) {
          return false;
        }
        if (selectedStatus === "favorites" && !g.isFavorite) {
          return false;
        }
        if (
          selectedStatus !== "all" &&
          selectedStatus !== "favorites" &&
          g.completionStatus !== selectedStatus
        ) {
          return false;
        }
        if (
          selectedCollectionId &&
          !g.collectionIds.includes(selectedCollectionId)
        ) {
          return false;
        }
        if (
          q &&
          !g.title.toLowerCase().includes(q) &&
          !g.genres.some((gn) => gn.toLowerCase().includes(q)) &&
          !g.tags.some((tg) => tg.toLowerCase().includes(q))
        ) {
          return false;
        }
        return true;
      })
      .sort((a, b) => {
        if (sortBy === "playtime") {
          return b.totalPlaytimeSeconds - a.totalPlaytimeSeconds;
        }
        if (sortBy === "last_played") {
          const ta = a.lastPlayedUtc ? Date.parse(a.lastPlayedUtc) : 0;
          const tb = b.lastPlayedUtc ? Date.parse(b.lastPlayedUtc) : 0;
          return tb - ta;
        }
        if (sortBy === "rating") {
          return (b.personalRating ?? 0) - (a.personalRating ?? 0);
        }
        return a.title.localeCompare(b.title);
      });
  }, [
    games,
    search,
    selectedCollectionId,
    selectedSource,
    selectedStatus,
    sortBy,
  ]);

  async function handleSync() {
    try {
      setSyncing(true);
      setSyncNote(null);
      const report = await onSyncLibrary();
      setSyncNote(
        `Synced ${report.steamLibrariesChecked} Steam lib(s), ${report.scanDirsChecked} folder(s): +${report.gamesDiscovered + report.standaloneDiscovered} new, ${report.gamesUpdated} verified.`
      );
    } catch (err) {
      setSyncNote(err instanceof Error ? err.message : String(err));
    } finally {
      setSyncing(false);
    }
  }

  async function handleFetchMissingArt() {
    try {
      setFetchingArt(true);
      setSyncNote(null);
      const count = await onFetchMissingArtwork();
      setSyncNote(
        count > 0
          ? `Fetched and cached local posters for ${count} game(s).`
          : "No additional missing posters found."
      );
    } catch (err) {
      setSyncNote(err instanceof Error ? err.message : String(err));
    } finally {
      setFetchingArt(false);
    }
  }

  const missingCoversCount = games.filter((g) => !g.coverPath).length;
  const activeCollection = collections.find((c) => c.id === selectedCollectionId);
  const heading = activeCollection
    ? activeCollection.name
    : selectedSource !== "all"
      ? `${formatSourceLabel(selectedSource)} Games`
      : selectedStatus === "favorites"
        ? "Favourites"
        : selectedStatus !== "all"
          ? `${selectedStatus.charAt(0).toUpperCase()}${selectedStatus.slice(1)}`
          : "All Games";

  return (
    <div className="flex h-full flex-col">
      {/* Header matching Screenshots 1 & 3 */}
      <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.06] px-6 py-4">
        <div className="flex items-baseline gap-3">
          <h1 className="text-xl font-semibold tracking-tight text-white">
            {heading}
          </h1>
          <span className="tabular-nums text-xs font-medium text-[#6e6e7c]">
            ({filteredGames.length})
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          <div className="relative">
            <Search className="pointer-events-none absolute top-1/2 left-3 h-3.5 w-3.5 -translate-y-1/2 text-[#6e6e7c]" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search title, genre, tag..."
              className="h-8 w-52 rounded-lg border border-white/[0.08] bg-[#14141a] pr-3 pl-8 text-xs text-white placeholder-[#6e6e7c] outline-none transition-colors focus:border-[#e11d74]"
            />
          </div>

          <select
            value={sortBy}
            onChange={(e) => setSortBy(e.target.value as SortField)}
            className="h-8 rounded-lg border border-white/[0.08] bg-[#14141a] px-2.5 text-xs font-medium text-[#d4d4dc] outline-none"
          >
            <option value="title">Name</option>
            <option value="playtime">Most Played</option>
            <option value="last_played">Last Played</option>
            <option value="rating">Personal Rating</option>
          </select>

          <div className="flex items-center rounded-lg border border-white/[0.08] bg-[#14141a] p-0.5">
            <button
              type="button"
              onClick={() => setViewMode("poster")}
              title="Poster Grid"
              className={`rounded-md p-1.5 transition-colors ${
                viewMode === "poster"
                  ? "bg-[#22222c] text-white"
                  : "text-[#6e6e7c] hover:text-white"
              }`}
            >
              <LayoutGrid className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => setViewMode("cards")}
              title="Detailed Cards"
              className={`rounded-md p-1.5 transition-colors ${
                viewMode === "cards"
                  ? "bg-[#22222c] text-white"
                  : "text-[#6e6e7c] hover:text-white"
              }`}
            >
              <List className="h-3.5 w-3.5" />
            </button>
          </div>

          {missingCoversCount > 0 && (
            <button
              type="button"
              disabled={fetchingArt}
              onClick={() => void handleFetchMissingArt()}
              title="Download and cache posters for local games missing cover artwork"
              className="flex h-8 items-center gap-1.5 rounded-lg border border-white/10 bg-[#181820] px-3 text-xs font-medium text-[#e4e4ec] transition-colors hover:bg-[#22222c] disabled:opacity-50"
            >
              <ImageDown
                className={`h-3.5 w-3.5 text-[#f472b6] ${fetchingArt ? "animate-pulse" : ""}`}
              />
              {fetchingArt
                ? "Fetching..."
                : `Fetch Posters (${missingCoversCount})`}
            </button>
          )}

          <button
            type="button"
            disabled={syncing}
            onClick={() => void handleSync()}
            className="flex h-8 items-center gap-1.5 rounded-lg border border-white/10 bg-[#181820] px-3 text-xs font-medium text-[#e4e4ec] transition-colors hover:bg-[#22222c] disabled:opacity-50"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${syncing ? "animate-spin" : ""}`}
            />
            {syncing ? "Syncing..." : "Sync Library"}
          </button>

          <button
            type="button"
            onClick={onOpenRegisterModal}
            className="flex h-8 items-center gap-1.5 rounded-lg bg-[#e11d74] px-3 text-xs font-medium text-white transition-opacity hover:opacity-90"
          >
            <Plus className="h-3.5 w-3.5" />
            Add Game
          </button>
        </div>
      </div>

      {syncNote && (
        <div className="border-b border-white/[0.06] bg-[#121218] px-6 py-2 text-xs text-[#b4b4c0]">
          {syncNote}
        </div>
      )}

      {/* Content */}
      <div className="flex-1 overflow-y-auto p-6">
        {filteredGames.length === 0 ? (
          <div className="flex h-full min-h-[340px] flex-col items-center justify-center rounded-xl border border-dashed border-white/[0.08] bg-[#111116] p-8 text-center">
            <div className="flex h-12 w-12 items-center justify-center rounded-xl border border-white/[0.08] bg-[#181820] text-[#9a9aa6]">
              <Gamepad2 className="h-6 w-6" />
            </div>
            <h2 className="mt-4 text-base font-medium text-white">
              {games.length === 0
                ? "Your local game library is empty"
                : "No games match the current filter"}
            </h2>
            <p className="mt-1.5 max-w-md text-xs leading-relaxed text-[#7c7c8a]">
              Click Sync Library to auto-discover installed Steam games and
              configured directories, or register any standalone executable
              manually.
            </p>
            <div className="mt-5 flex items-center gap-3">
              <button
                type="button"
                onClick={() => void handleSync()}
                className="flex items-center gap-2 rounded-lg border border-white/10 bg-[#1a1a22] px-4 py-2 text-xs font-medium text-white hover:bg-[#22222c]"
              >
                <RefreshCw className="h-3.5 w-3.5" />
                Sync Steam & Folders
              </button>
              <button
                type="button"
                onClick={onOpenRegisterModal}
                className="flex items-center gap-2 rounded-lg bg-[#e11d74] px-4 py-2 text-xs font-medium text-white hover:opacity-90"
              >
                <Plus className="h-3.5 w-3.5" />
                Register Executable
              </button>
            </div>
          </div>
        ) : viewMode === "poster" ? (
          /* Poster Grid (Screenshot 1 aesthetic) */
          <>
          <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6">
            {filteredGames.slice(0, visibleCount).map((game) => {
              const cover = assetThumbUrl(game.coverPath);
              return (
                <button
                  key={game.id}
                  type="button"
                  onClick={() => onSelectGame(game.id)}
                  className="group relative aspect-[3/4] overflow-hidden rounded-xl border border-white/[0.07] bg-[#14141a] text-left transition-transform duration-150 hover:-translate-y-0.5 hover:border-white/25"
                >
                  {cover ? (
                    <img
                      src={cover}
                      alt={game.title}
                      className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
                    />
                  ) : (
                    <div
                      className="flex h-full w-full flex-col items-center justify-center p-4"
                      style={{
                        background: game.dominantColor
                          ? `linear-gradient(155deg, ${game.dominantColor}33, #111117 75%)`
                          : "linear-gradient(155deg, #1d1d27, #101016 75%)",
                      }}
                    >
                      <span className="text-2xl font-bold tracking-tight text-white/25">
                        {game.title.slice(0, 2).toUpperCase()}
                      </span>
                    </div>
                  )}

                  {/* Top-right Source / Live Pill */}
                  <div className="absolute top-2.5 right-2.5 flex items-center gap-1.5 rounded-md bg-black/75 px-2 py-0.5 text-[10px] font-medium text-[#e4e4ec] backdrop-blur-sm">
                    {game.isRunning && (
                      <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-rose-500" />
                    )}
                    {game.isRunning
                      ? "1 live"
                      : formatSourceLabel(game.primarySource)}
                  </div>

                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void onToggleFavorite(game.id, !game.isFavorite);
                    }}
                    title={
                      game.isFavorite
                        ? "Remove from Favourites"
                        : "Add to Favourites"
                    }
                    className={`absolute top-2.5 left-2.5 z-10 rounded-md p-1 backdrop-blur-sm transition-opacity ${
                      game.isFavorite
                        ? "bg-black/75 text-amber-400 opacity-100"
                        : "bg-black/60 text-[#a1a1aa] opacity-0 hover:text-amber-300 group-hover:opacity-100"
                    }`}
                  >
                    <Star
                      className={`h-3.5 w-3.5 ${game.isFavorite ? "fill-current" : ""}`}
                    />
                  </button>

                  {/* Bottom Gradient Scrim */}
                  <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/95 via-black/75 to-transparent p-3 pt-12">
                    <div className="truncate text-sm font-medium text-white">
                      {game.title}
                    </div>
                    <div className="mt-1 flex items-center gap-2 text-[11px] text-[#b4b4c0]">
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          game.completionStatus === "completed"
                            ? "bg-emerald-400"
                            : game.completionStatus === "playing"
                              ? "bg-amber-400"
                              : game.completionStatus === "backlog"
                                ? "bg-sky-400"
                                : "bg-[#6e6e7c]"
                        }`}
                      />
                      <span className="tabular-nums">
                        {game.totalPlaytimeSeconds > 0
                          ? formatDuration(game.totalPlaytimeSeconds)
                          : "Unplayed"}
                      </span>
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
          {visibleCount < filteredGames.length && (
            <div className="mt-5 text-center">
              <button
                type="button"
                onClick={() => setVisibleCount((c) => c + 60)}
                className="rounded-lg border border-white/10 bg-[#1a1a22] px-4 py-2 text-xs text-white hover:bg-[#22222c]"
              >
                Show more ({filteredGames.length - visibleCount} remaining)
              </button>
            </div>
          )}
          </>
        ) : (
          /* Detailed Card Grid (Screenshot 3 aesthetic with cover-matched ambient tint) */
          <>
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
            {filteredGames.slice(0, visibleCount).map((game) => {
              const cover = assetThumbUrl(game.coverPath);
              const tint = game.dominantColor ?? "#262636";
              return (
                <button
                  key={game.id}
                  type="button"
                  onClick={() => onSelectGame(game.id)}
                  style={{
                    background: `linear-gradient(125deg, ${tint}26 0%, #14141a 65%)`,
                  }}
                  className="group flex items-stretch gap-4 rounded-xl border border-white/[0.08] p-3.5 text-left transition-all hover:border-white/20"
                >
                  <div className="h-28 w-20 shrink-0 overflow-hidden rounded-lg border border-white/[0.08] bg-[#1a1a22]">
                    {cover ? (
                      <img
                        src={cover}
                        alt={game.title}
                        className="h-full w-full object-cover"
                      />
                    ) : (
                      <div className="flex h-full w-full items-center justify-center text-sm font-bold text-white/25">
                        {game.title.slice(0, 2).toUpperCase()}
                      </div>
                    )}
                  </div>

                  <div className="flex min-w-0 flex-1 flex-col justify-between py-0.5">
                    <div>
                      <div className="flex items-start justify-between gap-2">
                        <h3 className="truncate text-sm font-semibold text-white">
                          {game.title}
                        </h3>
                        <div className="flex shrink-0 items-center gap-1.5">
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              void onToggleFavorite(game.id, !game.isFavorite);
                            }}
                            title={
                              game.isFavorite
                                ? "Remove from Favourites"
                                : "Add to Favourites"
                            }
                            className={`rounded p-1 ${
                              game.isFavorite
                                ? "text-amber-400"
                                : "text-[#6e6e7c] hover:text-amber-300"
                            }`}
                          >
                            <Star
                              className={`h-3.5 w-3.5 ${game.isFavorite ? "fill-current" : ""}`}
                            />
                          </button>
                          <span className="rounded bg-black/40 px-1.5 py-0.5 text-[10px] font-medium text-[#c4c4d0]">
                            {game.isRunning
                              ? "Live"
                              : formatSourceLabel(game.primarySource)}
                          </span>
                        </div>
                      </div>
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        <span className="rounded-full bg-white/[0.08] px-2 py-0.5 text-[10px] font-medium capitalize text-[#d4d4dc]">
                          {game.completionStatus}
                        </span>
                        {game.genres.slice(0, 2).map((genre) => (
                          <span
                            key={genre}
                            className="rounded-full bg-white/[0.06] px-2 py-0.5 text-[10px] text-[#a1a1aa]"
                          >
                            {genre}
                          </span>
                        ))}
                      </div>
                    </div>

                    <div className="flex items-end justify-between">
                      <div className="text-[10px] font-medium tracking-wider text-[#8e8e9c] uppercase">
                        Total Time Played:{" "}
                        <span className="tabular-nums text-white">
                          {formatDuration(game.totalPlaytimeSeconds)}
                        </span>
                      </div>
                      <div className="flex h-7 w-7 items-center justify-center rounded-full bg-white text-[#0b0b0f] transition-transform group-hover:scale-105">
                        <Play className="ml-0.5 h-3.5 w-3.5 fill-current" />
                      </div>
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
          {visibleCount < filteredGames.length && (
            <div className="mt-5 text-center">
              <button
                type="button"
                onClick={() => setVisibleCount((c) => c + 60)}
                className="rounded-lg border border-white/10 bg-[#1a1a22] px-4 py-2 text-xs text-white hover:bg-[#22222c]"
              >
                Show more ({filteredGames.length - visibleCount} remaining)
              </button>
            </div>
          )}
          </>
        )}
      </div>
    </div>
  );
}
