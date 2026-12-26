import { useCallback, useEffect, useState } from "react";
import { ActivityView } from "./components/ActivityView";
import { BacklogView } from "./components/BacklogView";
import { DashboardView } from "./components/DashboardView";
import { GameDetailView } from "./components/GameDetailView";
import { LibraryView } from "./components/LibraryView";
import { ProfileView } from "./components/ProfileView";
import { RegisterGameModal } from "./components/RegisterGameModal";
import { SettingsView } from "./components/SettingsView";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { StatsView } from "./components/StatsView";
import {
  createCollection,
  deleteCollection,
  fetchAllMissingArtwork,
  getBootstrapState,
  isTauriRuntime,
  registerGame,
  setAppSetting,
  setGameFavorite,
  setGlobalTrackingPaused,
  subscribeTrackerUpdates,
  syncLibrary,
} from "./lib/api";
import type {
  BootstrapPayload,
  CompletionStatus,
  InstallSource,
  RegisterGamePayload,
} from "./types/companion";

export function App() {
  const [data, setData] = useState<BootstrapPayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>("library");
  const [selectedGameId, setSelectedGameId] = useState<string | null>(null);
  const [selectedSource, setSelectedSource] = useState<InstallSource | "all">(
    "all"
  );
  const [selectedStatus, setSelectedStatus] = useState<
    CompletionStatus | "all" | "favorites"
  >("all");
  const [selectedCollectionId, setSelectedCollectionId] = useState<
    string | null
  >(null);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [registerModalOpen, setRegisterModalOpen] = useState(false);

  const loadState = useCallback(async () => {
    if (!isTauriRuntime()) {
      setError(
        "Desktop backend not detected. Launch via `cargo tauri dev` or the native binary to connect to SQLite and OS process adapters."
      );
      return;
    }
    try {
      const payload = await getBootstrapState();
      setData(payload);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadState();
  }, [loadState]);

  // Event-driven updates from background Rust tracker engine (without full library polling).
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | undefined;
    let prevActiveCount = 0;

    void subscribeTrackerUpdates((snap) => {
      setData((prev) => (prev ? { ...prev, tracker: snap } : prev));
      if (snap.activeSessions.length !== prevActiveCount) {
        prevActiveCount = snap.activeSessions.length;
        void loadState();
      }
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
    };
  }, [loadState]);

  async function handleRegisterGame(
    payload: RegisterGamePayload,
    fetchOnline: boolean
  ) {
    await registerGame(payload, fetchOnline);
    await loadState();
  }

  async function handleFetchMissingArtwork() {
    const count = await fetchAllMissingArtwork(true);
    await loadState();
    return count;
  }

  async function handleToggleFavorite(gameId: string, nextValue: boolean) {
    await setGameFavorite(gameId, nextValue);
    await loadState();
  }

  async function handleCreateCollection(name: string) {
    await createCollection(name);
    await loadState();
  }

  async function handleDeleteCollection(id: string) {
    await deleteCollection(id);
    if (selectedCollectionId === id) {
      setSelectedCollectionId(null);
    }
    await loadState();
  }

  async function handleToggleSetting(key: string, value: string) {
    await setAppSetting(key, value);
    await loadState();
  }

  async function handleToggleGlobalPause() {
    if (!data) return;
    const snap = await setGlobalTrackingPaused(!data.tracker.globallyPaused);
    setData((prev) => (prev ? { ...prev, tracker: snap } : prev));
  }

  async function handleSyncLibrary() {
    const report = await syncLibrary();
    await loadState();
    return report;
  }

  function handleSelectGame(gameId: string) {
    setSelectedGameId(gameId);
  }

  function handleRandomGame() {
    if (!data || data.games.length === 0) return;
    const pick = data.games[Math.floor(Math.random() * data.games.length)];
    setSelectedGameId(pick.id);
  }

  if (error) {
    return (
      <div className="flex h-screen items-center justify-center bg-[#0b0b0f] p-6">
        <div className="max-w-lg rounded-xl border border-white/10 bg-[#14141a] p-6">
          <h1 className="text-base font-semibold text-white">
            Universal Gaming Companion
          </h1>
          <p className="mt-2 text-xs leading-relaxed text-[#a1a1aa]">{error}</p>
        </div>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="flex h-screen items-center justify-center bg-[#0b0b0f] text-xs text-[#7c7c8a]">
        Initializing local SQLite store and process adapter...
      </div>
    );
  }

  const xpTotal =
    Math.floor(data.summary.totalPlaytimeSeconds / 3600) * 100 +
    data.summary.totalCompletedGames * 250 +
    data.summary.totalSessions * 15;
  const level = Math.floor(xpTotal / 1500) + 1;

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#0b0b0f] text-[#f4f4f6]">
      <Sidebar
        activeTab={activeTab}
        onSelectTab={(tab) => {
          setSelectedGameId(null);
          setActiveTab(tab);
        }}
        games={data.games}
        collections={data.collections}
        profile={data.profile}
        platform={data.platform}
        tracker={data.tracker}
        level={level}
        xpTotal={xpTotal}
        selectedSource={selectedSource}
        onSelectSource={(src) => {
          setSelectedGameId(null);
          setSelectedSource(src);
        }}
        selectedStatus={selectedStatus}
        onSelectStatus={(st) => {
          setSelectedGameId(null);
          setSelectedStatus(st);
        }}
        selectedCollectionId={selectedCollectionId}
        onSelectCollectionId={(cid) => {
          setSelectedGameId(null);
          setSelectedCollectionId(cid);
        }}
        onCreateCollection={handleCreateCollection}
        onDeleteCollection={handleDeleteCollection}
        onRandomGame={handleRandomGame}
        onToggleGlobalPause={handleToggleGlobalPause}
        collapsed={sidebarCollapsed}
        onToggleCollapse={() => setSidebarCollapsed((v) => !v)}
      />

      <main className="min-w-0 flex-1 bg-[#0b0b0f]">
        {selectedGameId ? (
          <GameDetailView
            gameId={selectedGameId}
            collections={data.collections}
            onBack={() => setSelectedGameId(null)}
            onChanged={loadState}
          />
        ) : activeTab === "library" ? (
          <LibraryView
            games={data.games}
            collections={data.collections}
            selectedSource={selectedSource}
            selectedStatus={selectedStatus}
            selectedCollectionId={selectedCollectionId}
            onOpenRegisterModal={() => setRegisterModalOpen(true)}
            onSelectGame={handleSelectGame}
            onToggleFavorite={handleToggleFavorite}
            onSyncLibrary={handleSyncLibrary}
            onFetchMissingArtwork={handleFetchMissingArtwork}
          />
        ) : activeTab === "dashboard" ? (
          <DashboardView
            summary={data.summary}
            tracker={data.tracker}
            games={data.games}
            recentSessions={data.recentSessions}
            platform={data.platform}
            recoveredOnBoot={data.recoveredSessionsOnBoot}
            onOpenRegisterModal={() => setRegisterModalOpen(true)}
            onNavigateLibrary={() => setActiveTab("library")}
            onSelectGame={handleSelectGame}
            onToggleGlobalPause={handleToggleGlobalPause}
          />
        ) : activeTab === "stats" ? (
          <StatsView summary={data.summary} onSelectGame={handleSelectGame} />
        ) : activeTab === "activity" ? (
          <ActivityView
            sessions={data.recentSessions}
            games={data.games}
            onSelectGame={handleSelectGame}
            onChanged={loadState}
          />
        ) : activeTab === "backlog" ? (
          <BacklogView games={data.games} onSelectGame={handleSelectGame} />
        ) : activeTab === "profile" ? (
          <ProfileView
            profile={data.profile}
            summary={data.summary}
            games={data.games}
            level={level}
            xpTotal={xpTotal}
            onUpdated={loadState}
          />
        ) : (
          <SettingsView
            dbPath={data.dbPath}
            platform={data.platform}
            settings={data.settings}
            exclusions={data.exclusions}
            onToggleSetting={handleToggleSetting}
            onReload={loadState}
          />
        )}
      </main>

      <RegisterGameModal
        open={registerModalOpen}
        defaultFetchOnline={
          data.settings["privacy.online_metadata_enabled"] === "true"
        }
        onClose={() => setRegisterModalOpen(false)}
        onSubmit={handleRegisterGame}
      />
    </div>
  );
}

export default App;
