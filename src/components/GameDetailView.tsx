import {
  ArrowLeft,
  Calendar,
  Clock,
  FolderOpen,
  ImagePlus,
  Plus,
  Save,
  Star,
  Target,
  Trash2,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type {
  Collection,
  CompletionStatus,
  GameDetails,
  PlaySession,
} from "../types/companion";
import {
  addLaunchTarget,
  addPlaytimeAdjustment,
  assetUrl,
  deleteGame,
  deleteLaunchTarget,
  discardSession,
  fetchGameOnlineArtwork,
  formatDateShort,
  formatDuration,
  formatSourceLabel,
  getGameDetails,
  pickNativePath,
  setGameArtwork,
  setGameFavorite,
  toggleLaunchTarget,
  updateGameMetadata,
  updateSessionDuration,
} from "../lib/api";

interface GameDetailViewProps {
  gameId: string;
  collections: Collection[];
  onBack: () => void;
  onChanged: () => Promise<void>;
}

export function GameDetailView({
  gameId,
  collections,
  onBack,
  onChanged,
}: GameDetailViewProps) {
  const [details, setDetails] = useState<GameDetails | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  // Editable metadata state
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [developer, setDeveloper] = useState("");
  const [publisher, setPublisher] = useState("");
  const [releaseDate, setReleaseDate] = useState("");
  const [status, setStatus] = useState<CompletionStatus>("unplayed");
  const [rating, setRating] = useState<string>("");
  const [goalHours, setGoalHours] = useState<string>("");
  const [notes, setNotes] = useState("");
  const [isFavorite, setIsFavorite] = useState(false);
  const [genresText, setGenresText] = useState("");
  const [tagsText, setTagsText] = useState("");
  const [selectedCollectionIds, setSelectedCollectionIds] = useState<string[]>(
    []
  );

  // Manual playtime adjustment & new target forms
  const [adjMinutes, setAdjMinutes] = useState("60");
  const [adjReason, setAdjReason] = useState("");
  const [newExePath, setNewExePath] = useState("");
  const [newExeLabel, setNewExeLabel] = useState("Secondary Binary");

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const d = await getGameDetails(gameId);
      setDetails(d);
      setTitle(d.game.title);
      setDescription(d.game.description ?? "");
      setDeveloper(d.game.developer ?? "");
      setPublisher(d.game.publisher ?? "");
      setReleaseDate(d.game.releaseDate ?? "");
      setStatus(d.game.completionStatus);
      setRating(d.game.personalRating ? String(d.game.personalRating) : "");
      setGoalHours(
        d.game.playtimeGoalSeconds
          ? String(Math.round(d.game.playtimeGoalSeconds / 3600))
          : ""
      );
      setNotes(d.game.personalNotes ?? "");
      setIsFavorite(d.game.isFavorite);
      setGenresText(d.genres.join(", "));
      setTagsText(d.tags.join(", "));
      setSelectedCollectionIds(d.collectionIds);
    } finally {
      setLoading(false);
    }
  }, [gameId]);

  useEffect(() => {
    void load();
  }, [load]);

  async function handleSaveMetadata() {
    if (!details) return;
    setSaving(true);
    setMessage(null);
    try {
      const parsedRating = rating ? Number(rating) : null;
      const parsedGoal = goalHours
        ? Math.max(0, Math.round(Number(goalHours) * 3600))
        : null;

      await updateGameMetadata({
        gameId: details.game.id,
        title,
        description: description.trim() || null,
        developer: developer.trim() || null,
        publisher: publisher.trim() || null,
        releaseDate: releaseDate.trim() || null,
        completionStatus: status,
        personalRating:
          parsedRating && parsedRating >= 1 && parsedRating <= 10
            ? parsedRating
            : null,
        personalNotes: notes.trim() || null,
        playtimeGoalSeconds: parsedGoal,
        isFavorite,
        genres: genresText
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        tags: tagsText
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        collectionIds: selectedCollectionIds,
      });
      await load();
      await onChanged();
      setMessage("Game profile saved.");
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  async function handlePickArt(kind: "cover" | "hero") {
    const path = await pickNativePath("image");
    if (!path) return;
    await setGameArtwork(gameId, kind, path);
    await load();
    await onChanged();
  }

  async function handleAddAdjustment(e: React.FormEvent) {
    e.preventDefault();
    const mins = Number(adjMinutes);
    if (!Number.isFinite(mins) || mins === 0 || !adjReason.trim()) return;
    await addPlaytimeAdjustment(gameId, Math.round(mins * 60), adjReason);
    setAdjReason("");
    await load();
    await onChanged();
  }

  async function handleAddTarget(e: React.FormEvent) {
    e.preventDefault();
    if (!newExePath.trim()) return;
    await addLaunchTarget({
      gameId,
      label: newExeLabel.trim() || "Executable",
      executablePath: newExePath.trim(),
    });
    setNewExePath("");
    await load();
  }

  async function handleDeleteGame() {
    await deleteGame(gameId);
    await onChanged();
    onBack();
  }

  if (loading || !details) {
    return (
      <div className="flex h-full items-center justify-center text-xs text-[#7c7c8a]">
        Loading game profile...
      </div>
    );
  }

  const coverAsset = details.assets.find((a) => a.assetType === "cover");
  const heroAsset = details.assets.find((a) => a.assetType === "hero");
  const coverSrc = assetUrl(coverAsset?.localPath);
  const heroSrc = assetUrl(heroAsset?.localPath);
  const goalPct =
    details.game.playtimeGoalSeconds && details.game.playtimeGoalSeconds > 0
      ? Math.min(
          100,
          Math.round(
            (details.totalPlaytimeSeconds / details.game.playtimeGoalSeconds) *
              100
          )
        )
      : null;

  return (
    <div className="h-full overflow-y-auto">
      {/* Hero Banner */}
      <div className="relative h-56 w-full overflow-hidden border-b border-white/[0.06] bg-[#121218]">
        {heroSrc ? (
          <img
            src={heroSrc}
            alt={details.game.title}
            className="h-full w-full object-cover opacity-50"
          />
        ) : (
          <div
            className="h-full w-full"
            style={{
              background: coverAsset?.dominantColor
                ? `radial-gradient(circle at 30% 30%, ${coverAsset.dominantColor}44, #0d0d12 75%)`
                : "radial-gradient(circle at 30% 30%, #e11d7422, #0d0d12 75%)",
            }}
          />
        )}
        <div className="absolute inset-0 bg-gradient-to-t from-[#0b0b0f] via-[#0b0b0f]/55 to-transparent" />

        <div className="absolute top-4 left-6 flex items-center gap-2">
          <button
            type="button"
            onClick={onBack}
            className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-black/60 px-3 py-1.5 text-xs font-medium text-white backdrop-blur-sm hover:bg-black/80"
          >
            <ArrowLeft className="h-3.5 w-3.5" />
            Back to Library
          </button>
        </div>

        <div className="absolute top-4 right-6 flex items-center gap-2">
          <button
            type="button"
            onClick={() =>
              void fetchGameOnlineArtwork(gameId)
                .then(async (ok) => {
                  await load();
                  await onChanged();
                  setMessage(
                    ok
                      ? "Poster & details fetched and cached locally."
                      : "Could not find a matching poster online."
                  );
                })
                .catch((err) =>
                  setMessage(err instanceof Error ? err.message : String(err))
                )
            }
            className="flex items-center gap-1.5 rounded-lg border border-[#e11d74]/40 bg-black/65 px-3 py-1.5 text-xs text-[#f9a8d4] backdrop-blur-sm hover:bg-black/85"
          >
            <ImagePlus className="h-3.5 w-3.5" />
            Fetch Online Poster
          </button>
          <button
            type="button"
            onClick={() => void handlePickArt("cover")}
            className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-black/60 px-3 py-1.5 text-xs text-white backdrop-blur-sm hover:bg-black/80"
          >
            <ImagePlus className="h-3.5 w-3.5" />
            Set Cover
          </button>
          <button
            type="button"
            onClick={() => void handlePickArt("hero")}
            className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-black/60 px-3 py-1.5 text-xs text-white backdrop-blur-sm hover:bg-black/80"
          >
            <ImagePlus className="h-3.5 w-3.5" />
            Set Hero
          </button>
        </div>

        <div className="absolute right-6 bottom-5 left-6 flex items-end gap-5">
          <div className="h-28 w-20 shrink-0 overflow-hidden rounded-xl border border-white/15 bg-[#181820] shadow-xl">
            {coverSrc ? (
              <img
                src={coverSrc}
                alt={details.game.title}
                className="h-full w-full object-cover"
              />
            ) : (
              <div className="flex h-full w-full items-center justify-center text-lg font-bold text-white/30">
                {details.game.title.slice(0, 2).toUpperCase()}
              </div>
            )}
          </div>

          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2.5">
              <h1 className="truncate text-2xl font-bold tracking-tight text-white">
                {details.game.title}
              </h1>
              <button
                type="button"
                onClick={() => {
                  const next = !isFavorite;
                  setIsFavorite(next);
                  void setGameFavorite(details.game.id, next).then(onChanged);
                }}
                className={`rounded-lg p-1.5 transition-colors ${
                  isFavorite
                    ? "bg-amber-400/15 text-amber-400"
                    : "bg-white/[0.06] text-[#7c7c8a] hover:text-white"
                }`}
                title={isFavorite ? "Remove from Favourites" : "Add to Favourites"}
              >
                <Star
                  className={`h-4 w-4 ${isFavorite ? "fill-current" : ""}`}
                />
              </button>
            </div>
            <div className="mt-1 flex flex-wrap items-center gap-3 text-xs text-[#a1a1aa]">
              {details.game.developer && <span>{details.game.developer}</span>}
              {details.installations.map((inst) => (
                <span
                  key={inst.id}
                  className="rounded bg-white/[0.08] px-2 py-0.5 text-[11px] font-medium text-[#e4e4ec]"
                >
                  {formatSourceLabel(inst.source)}
                </span>
              ))}
            </div>
          </div>
        </div>
      </div>

      <div className="space-y-5 p-6">
        {/* Summary Stats Bar */}
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-3.5">
            <div className="flex items-center gap-1.5 text-[11px] text-[#7c7c8a]">
              <Clock className="h-3.5 w-3.5 text-[#e11d74]" />
              Lifetime Playtime
            </div>
            <div className="tabular-nums mt-1 text-lg font-semibold text-white">
              {formatDuration(details.totalPlaytimeSeconds)}
            </div>
          </div>
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-3.5">
            <div className="text-[11px] text-[#7c7c8a]">Total Sessions</div>
            <div className="tabular-nums mt-1 text-lg font-semibold text-white">
              {details.sessionCount}
            </div>
          </div>
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-3.5">
            <div className="text-[11px] text-[#7c7c8a]">Avg Session</div>
            <div className="tabular-nums mt-1 text-lg font-semibold text-white">
              {formatDuration(details.averageSessionSeconds)}
            </div>
          </div>
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-3.5">
            <div className="text-[11px] text-[#7c7c8a]">Longest Session</div>
            <div className="tabular-nums mt-1 text-lg font-semibold text-white">
              {formatDuration(details.longestSessionSeconds)}
            </div>
          </div>
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-3.5">
            <div className="flex items-center gap-1.5 text-[11px] text-[#7c7c8a]">
              <Calendar className="h-3.5 w-3.5" />
              Last Played
            </div>
            <div className="mt-1 text-sm font-semibold text-white">
              {formatDateShort(details.lastPlayedUtc)}
            </div>
          </div>
        </div>

        {goalPct !== null && (
          <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
            <div className="flex items-center justify-between text-xs">
              <span className="flex items-center gap-1.5 font-medium text-white">
                <Target className="h-3.5 w-3.5 text-[#e11d74]" />
                Playtime Goal Progress
              </span>
              <span className="tabular-nums text-[#a1a1aa]">
                {formatDuration(details.totalPlaytimeSeconds)} /{" "}
                {formatDuration(details.game.playtimeGoalSeconds ?? 0)} (
                {goalPct}%)
              </span>
            </div>
            <div className="mt-2 h-2 overflow-hidden rounded-full bg-white/[0.06]">
              <div
                className="h-full rounded-full bg-[#e11d74] transition-all"
                style={{ width: `${goalPct}%` }}
              />
            </div>
          </div>
        )}

        {/* Per-Game 14-Day Gaming Activity Chart */}
        <GameActivityChart sessions={details.sessions} />

        {/* Two-Column Details & Tracking Config */}
        <div className="grid grid-cols-1 gap-5 lg:grid-cols-3">
          {/* Metadata & Backlog Form */}
          <div className="space-y-4 rounded-xl border border-white/[0.07] bg-[#131319] p-5 lg:col-span-2">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold text-white">
                Game Profile & Backlog Details
              </h2>
              <button
                type="button"
                disabled={saving}
                onClick={() => void handleSaveMetadata()}
                className="flex items-center gap-1.5 rounded-lg bg-[#e11d74] px-3.5 py-1.5 text-xs font-medium text-white hover:opacity-90 disabled:opacity-50"
              >
                <Save className="h-3.5 w-3.5" />
                {saving ? "Saving..." : "Save Changes"}
              </button>
            </div>

            {message && (
              <div className="rounded-lg border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
                {message}
              </div>
            )}

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Title
                </label>
                <input
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Completion Status
                </label>
                <select
                  value={status}
                  onChange={(e) =>
                    setStatus(e.target.value as CompletionStatus)
                  }
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none"
                >
                  <option value="unplayed">Unplayed</option>
                  <option value="backlog">Backlog</option>
                  <option value="playing">Currently Playing</option>
                  <option value="completed">Completed</option>
                  <option value="paused">Paused</option>
                  <option value="dropped">Dropped</option>
                </select>
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Developer
                </label>
                <input
                  value={developer}
                  onChange={(e) => setDeveloper(e.target.value)}
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Publisher
                </label>
                <input
                  value={publisher}
                  onChange={(e) => setPublisher(e.target.value)}
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Release Date
                </label>
                <input
                  type="text"
                  placeholder="YYYY-MM-DD"
                  value={releaseDate}
                  onChange={(e) => setReleaseDate(e.target.value)}
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
              </div>
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                    Rating (1–10)
                  </label>
                  <input
                    type="number"
                    min={1}
                    max={10}
                    value={rating}
                    onChange={(e) => setRating(e.target.value)}
                    className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                    Goal (Hours)
                  </label>
                  <input
                    type="number"
                    min={0}
                    value={goalHours}
                    onChange={(e) => setGoalHours(e.target.value)}
                    className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                  />
                </div>
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Genres (comma-separated)
                </label>
                <input
                  value={genresText}
                  onChange={(e) => setGenresText(e.target.value)}
                  placeholder="Action, RPG, Metroidvania"
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                  Tags (comma-separated)
                </label>
                <input
                  value={tagsText}
                  onChange={(e) => setTagsText(e.target.value)}
                  placeholder="Steam Deck, Co-op, Replay"
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
                />
              </div>
            </div>

            {collections.length > 0 && (
              <div>
                <label className="mb-1.5 block text-[11px] text-[#8e8e9c]">
                  Collections
                </label>
                <div className="flex flex-wrap gap-2">
                  {collections.map((c) => {
                    const checked = selectedCollectionIds.includes(c.id);
                    return (
                      <button
                        key={c.id}
                        type="button"
                        onClick={() =>
                          setSelectedCollectionIds((prev) =>
                            checked
                              ? prev.filter((x) => x !== c.id)
                              : [...prev, c.id]
                          )
                        }
                        className={`rounded-lg border px-2.5 py-1 text-xs transition-colors ${
                          checked
                            ? "border-[#e11d74] bg-[#e11d74]/20 text-white"
                            : "border-white/10 bg-[#0e0e13] text-[#9a9aa6]"
                        }`}
                      >
                        {c.name}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            <div>
              <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                Description
              </label>
              <textarea
                rows={2}
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
              />
            </div>

            <div>
              <label className="mb-1 block text-[11px] text-[#8e8e9c]">
                Personal Notes
              </label>
              <textarea
                rows={3}
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
                placeholder="Write notes, build ideas, mods installed..."
                className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
              />
            </div>
          </div>

          {/* Right Column: Launch Targets & Manual Adjustment */}
          <div className="space-y-4">
            <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
              <h2 className="text-sm font-semibold text-white">
                Process Detection Targets
              </h2>
              <div className="mt-3 space-y-2">
                {details.launchTargets.map((t) => (
                  <div
                    key={t.id}
                    className="rounded-lg border border-white/[0.06] bg-[#0e0e13] p-2.5 text-xs"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-medium text-white">{t.label}</span>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() =>
                            void toggleLaunchTarget(t.id, !t.isEnabled).then(
                              load
                            )
                          }
                          className={`rounded px-1.5 py-0.5 text-[10px] ${
                            t.isEnabled
                              ? "bg-emerald-500/15 text-emerald-400"
                              : "bg-white/10 text-[#7c7c8a]"
                          }`}
                        >
                          {t.isEnabled ? "Enabled" : "Disabled"}
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            void deleteLaunchTarget(t.id).then(load)
                          }
                          className="text-[#6e6e7c] hover:text-rose-400"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                    <div className="mt-1 break-all font-mono text-[10px] text-[#7c7c8a]">
                      {t.executablePath}
                    </div>
                  </div>
                ))}
              </div>

              <form onSubmit={handleAddTarget} className="mt-3 space-y-2">
                <input
                  value={newExeLabel}
                  onChange={(e) => setNewExeLabel(e.target.value)}
                  placeholder="Target label"
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1.5 text-xs text-white outline-none"
                />
                <div className="flex gap-1.5">
                  <input
                    value={newExePath}
                    onChange={(e) => setNewExePath(e.target.value)}
                    placeholder="Executable path..."
                    className="min-w-0 flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1.5 font-mono text-xs text-white outline-none"
                  />
                  <button
                    type="button"
                    onClick={() =>
                      void pickNativePath("executable").then((p) => {
                        if (p) setNewExePath(p);
                      })
                    }
                    className="rounded-lg border border-white/10 bg-[#1a1a22] px-2 text-xs text-white"
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                  </button>
                </div>
                <button
                  type="submit"
                  className="flex w-full items-center justify-center gap-1 rounded-lg border border-white/10 bg-[#1a1a22] py-1.5 text-xs font-medium text-white hover:bg-[#22222c]"
                >
                  <Plus className="h-3.5 w-3.5" />
                  Add Executable
                </button>
              </form>
            </div>

            {/* Manual Playtime Adjustment */}
            <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
              <h2 className="text-sm font-semibold text-white">
                Manual Playtime Adjustment
              </h2>
              <form onSubmit={handleAddAdjustment} className="mt-3 space-y-2">
                <div className="flex gap-2">
                  <input
                    type="number"
                    value={adjMinutes}
                    onChange={(e) => setAdjMinutes(e.target.value)}
                    className="w-24 rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1.5 text-xs text-white outline-none"
                  />
                  <span className="self-center text-xs text-[#7c7c8a]">
                    minutes (+/-)
                  </span>
                </div>
                <input
                  value={adjReason}
                  onChange={(e) => setAdjReason(e.target.value)}
                  placeholder="Reason (e.g. Prior console playthrough)"
                  className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-1.5 text-xs text-white outline-none"
                />
                <button
                  type="submit"
                  className="w-full rounded-lg bg-white/10 py-1.5 text-xs font-medium text-white hover:bg-white/15"
                >
                  Record Adjustment
                </button>
              </form>
            </div>

            <button
              type="button"
              onClick={() => void handleDeleteGame()}
              className="flex w-full items-center justify-center gap-1.5 rounded-xl border border-rose-500/25 bg-rose-500/10 py-2.5 text-xs font-medium text-rose-300 hover:bg-rose-500/20"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Remove Game from Library
            </button>
          </div>
        </div>

        {/* Session History */}
        <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-5">
          <h2 className="text-sm font-semibold text-white">
            Recorded Sessions ({details.sessions.length})
          </h2>
          {details.sessions.length === 0 ? (
            <p className="mt-3 text-xs text-[#7c7c8a]">
              No play sessions recorded for this game yet.
            </p>
          ) : (
            <div className="mt-3 divide-y divide-white/[0.05]">
              {details.sessions.map((s) => (
                <div
                  key={s.id}
                  className="flex flex-wrap items-center justify-between gap-3 py-2.5 text-xs"
                >
                  <div>
                    <div className="text-white">
                      {formatDateShort(s.startedAtUtc)} ·{" "}
                      <span className="text-[#7c7c8a]">
                        {new Date(s.startedAtUtc).toLocaleTimeString()}
                      </span>
                    </div>
                    <div className="text-[11px] text-[#6e6e7c]">
                      {s.detectionMethod} · {s.status}
                      {s.recoveryNote ? ` (${s.recoveryNote})` : ""}
                    </div>
                  </div>
                  <div className="flex items-center gap-3">
                    <span className="tabular-nums font-medium text-white">
                      {formatDuration(s.activeDurationSeconds)}
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        const mins = Math.round(s.activeDurationSeconds / 60);
                        const next = window.prompt(
                          "Update active session duration (minutes):",
                          String(mins)
                        );
                        if (next !== null && !Number.isNaN(Number(next))) {
                          void updateSessionDuration(
                            s.id,
                            Math.max(0, Math.round(Number(next) * 60))
                          ).then(async () => {
                            await load();
                            await onChanged();
                          });
                        }
                      }}
                      className="rounded border border-white/10 px-2 py-0.5 text-[11px] text-[#a1a1aa] hover:text-white"
                    >
                      Edit
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void discardSession(s.id).then(async () => {
                          await load();
                          await onChanged();
                        })
                      }
                      className="rounded border border-rose-500/20 px-2 py-0.5 text-[11px] text-rose-300 hover:bg-rose-500/15"
                    >
                      Discard
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function GameActivityChart({ sessions }: { sessions: PlaySession[] }) {
  const days: { date: string; minutes: number }[] = [];
  const totals = new Map<string, number>();
  for (const s of sessions) {
    const day = s.startedAtUtc.slice(0, 10);
    totals.set(
      day,
      (totals.get(day) ?? 0) + Math.round(s.activeDurationSeconds / 60)
    );
  }
  const now = new Date();
  for (let i = 13; i >= 0; i--) {
    const d = new Date(now);
    d.setUTCDate(now.getUTCDate() - i);
    const key = d.toISOString().slice(0, 10);
    days.push({ date: key, minutes: totals.get(key) ?? 0 });
  }
  const maxMins = Math.max(30, ...days.map((d) => d.minutes));

  return (
    <div className="rounded-xl border border-white/[0.07] bg-[#131319] p-4">
      <div className="flex items-center justify-between text-xs">
        <span className="font-medium text-white">
          Gaming Activity (Last 14 Days)
        </span>
        <span className="text-[11px] text-[#7c7c8a]">Minutes per day</span>
      </div>
      <div className="mt-3 flex h-24 items-end gap-1.5">
        {days.map((d) => {
          const hPct =
            d.minutes > 0 ? Math.max(8, Math.round((d.minutes / maxMins) * 100)) : 3;
          return (
            <div
              key={d.date}
              title={`${d.date}: ${d.minutes}m`}
              className="flex flex-1 flex-col items-center gap-1"
            >
              <div className="flex h-16 w-full items-end">
                <div
                  className={`w-full rounded-t ${
                    d.minutes > 0 ? "bg-[#e11d74]" : "bg-white/[0.06]"
                  }`}
                  style={{ height: `${hPct}%` }}
                />
              </div>
              <span className="text-[9px] text-[#6e6e7c]">
                {d.date.slice(8)}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
