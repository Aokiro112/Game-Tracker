import { FolderOpen, X } from "lucide-react";
import { useState } from "react";
import type {
  CompletionStatus,
  InstallSource,
  RegisterGamePayload,
} from "../types/companion";
import { pickNativePath } from "../lib/api";

interface RegisterGameModalProps {
  open: boolean;
  defaultFetchOnline: boolean;
  onClose: () => void;
  onSubmit: (
    payload: RegisterGamePayload,
    fetchOnline: boolean
  ) => Promise<void>;
}

export function RegisterGameModal({
  open,
  defaultFetchOnline,
  onClose,
  onSubmit,
}: RegisterGameModalProps) {
  const [title, setTitle] = useState("");
  const [executablePath, setExecutablePath] = useState("");
  const [launchArgsPattern, setLaunchArgsPattern] = useState("");
  const [source, setSource] = useState<InstallSource>("manual");
  const [status, setStatus] = useState<CompletionStatus>("unplayed");
  const [developer, setDeveloper] = useState("");
  const [fetchOnline, setFetchOnline] = useState(defaultFetchOnline);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  if (!open) return null;

  async function handleBrowseExe() {
    try {
      const picked = await pickNativePath("executable");
      if (picked) {
        setExecutablePath(picked);
        if (!title.trim()) {
          const base = picked
            .replace(/\\/g, "/")
            .split("/")
            .pop()
            ?.replace(/\.(exe|x86_64|appimage)$/i, "");
          if (base) setTitle(base);
        }
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    if (!title.trim() || !executablePath.trim()) {
      setError("Both game title and executable path are required.");
      return;
    }
    try {
      setSaving(true);
      await onSubmit(
        {
          title: title.trim(),
          executablePath: executablePath.trim(),
          launchArgsPattern: launchArgsPattern.trim() || undefined,
          source,
          completionStatus: status,
          developer: developer.trim() || undefined,
        },
        fetchOnline
      );
      setTitle("");
      setExecutablePath("");
      setLaunchArgsPattern("");
      setDeveloper("");
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div className="w-full max-w-md rounded-xl border border-white/10 bg-[#14141a] p-5 shadow-2xl">
        <div className="flex items-center justify-between">
          <h2 className="text-base font-semibold text-white">
            Register Game Executable
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-[#7c7c8a] hover:bg-white/[0.06] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="mt-4 space-y-3.5">
          <div>
            <label className="mb-1 block text-xs font-medium text-[#b4b4c0]">
              Game Title
            </label>
            <input
              required
              type="text"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder="e.g. Hollow Knight"
              className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
            />
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-[#b4b4c0]">
              Executable Path
            </label>
            <div className="flex gap-2">
              <input
                required
                type="text"
                value={executablePath}
                onChange={(e) => setExecutablePath(e.target.value)}
                placeholder="/games/HollowKnight/hollow_knight.x86_64"
                className="min-w-0 flex-1 rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[#e11d74]"
              />
              <button
                type="button"
                onClick={() => void handleBrowseExe()}
                className="flex shrink-0 items-center gap-1.5 rounded-lg border border-white/10 bg-[#1a1a22] px-3 text-xs font-medium text-white hover:bg-[#22222c]"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                Browse
              </button>
            </div>
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-[#b4b4c0]">
              Command-Line Argument Filter (Optional)
            </label>
            <input
              type="text"
              value={launchArgsPattern}
              onChange={(e) => setLaunchArgsPattern(e.target.value)}
              placeholder="e.g. zelda_totk.nsp (useful for emulators)"
              className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[#e11d74]"
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="mb-1 block text-xs font-medium text-[#b4b4c0]">
                Source
              </label>
              <select
                value={source}
                onChange={(e) => setSource(e.target.value as InstallSource)}
                className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-2 text-xs text-white outline-none"
              >
                <option value="manual">Standalone / Local</option>
                <option value="steam">Steam</option>
                <option value="epic">Epic Games</option>
                <option value="gog">GOG</option>
                <option value="heroic">Heroic</option>
                <option value="lutris">Lutris</option>
                <option value="emulator">Emulator</option>
              </select>
            </div>

            <div>
              <label className="mb-1 block text-xs font-medium text-[#b4b4c0]">
                Status
              </label>
              <select
                value={status}
                onChange={(e) => setStatus(e.target.value as CompletionStatus)}
                className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-2.5 py-2 text-xs text-white outline-none"
              >
                <option value="unplayed">Unplayed</option>
                <option value="backlog">Backlog</option>
                <option value="playing">Playing</option>
                <option value="completed">Completed</option>
                <option value="paused">Paused</option>
                <option value="dropped">Dropped</option>
              </select>
            </div>
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-[#b4b4c0]">
              Developer (Optional)
            </label>
            <input
              type="text"
              value={developer}
              onChange={(e) => setDeveloper(e.target.value)}
              placeholder="e.g. Team Cherry"
              className="w-full rounded-lg border border-white/10 bg-[#0e0e13] px-3 py-2 text-xs text-white outline-none focus:border-[#e11d74]"
            />
          </div>

          <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-white/[0.07] bg-[#0e0e13] p-2.5 text-xs">
            <input
              type="checkbox"
              checked={fetchOnline}
              onChange={(e) => setFetchOnline(e.target.checked)}
              className="mt-0.5 accent-[#e11d74]"
            />
            <span className="leading-relaxed text-[#b4b4c0]">
              Auto-fetch poster &amp; game details online if not found locally
              <span className="block text-[10px] text-[#6e6e7c]">
                Downloaded artwork is cached locally on your device.
              </span>
            </span>
          </label>

          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
              {error}
            </div>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg border border-white/10 px-3.5 py-2 text-xs font-medium text-[#b4b4c0] hover:bg-white/[0.05]"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saving}
              className="rounded-lg bg-[#e11d74] px-4 py-2 text-xs font-medium text-white hover:opacity-90 disabled:opacity-50"
            >
              {saving ? "Saving..." : "Save Game"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
