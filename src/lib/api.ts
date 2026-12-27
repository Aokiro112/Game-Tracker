import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AnalyticsReport,
  AppResourceUsage,
  BootstrapPayload,
  Collection,
  FriendComparisonResult,
  FriendRequestRecord,
  GameDetails,
  GameLaunchTarget,
  GameLibraryEntry,
  GamingGroup,
  GeneratedInviteResult,
  GroupDashboard,
  LeaderboardRow,
  LibrarySyncReport,
  LocalProfile,
  P2pNetworkStatus,
  PeerIdentityInfo,
  ProcessProbeResult,
  RegisterGamePayload,
  SharingPermission,
  SignedDiscoveryRecord,
  SocialBootstrapPayload,
  TrackerStatusSnapshot,
  UpdateGamePayload,
  UpdateProfilePayload,
} from "../types/companion";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function getBootstrapState(): Promise<BootstrapPayload> {
  return invoke<BootstrapPayload>("get_bootstrap_state");
}

export function registerGame(
  input: RegisterGamePayload,
  fetchOnline?: boolean
): Promise<GameLibraryEntry> {
  return invoke<GameLibraryEntry>("register_game", { input, fetchOnline });
}

export function fetchGameOnlineArtwork(gameId: string): Promise<boolean> {
  return invoke<boolean>("fetch_game_online_artwork", { gameId });
}

export function fetchAllMissingArtwork(
  enableOnline?: boolean
): Promise<number> {
  return invoke<number>("fetch_all_missing_artwork", { enableOnline });
}

export function getGameDetails(gameId: string): Promise<GameDetails> {
  return invoke<GameDetails>("get_game_details", { gameId });
}

export function updateGameMetadata(
  input: UpdateGamePayload
): Promise<GameDetails> {
  return invoke<GameDetails>("update_game_metadata", { input });
}

export function deleteGame(gameId: string): Promise<void> {
  return invoke<void>("delete_game", { gameId });
}

export function setGameFavorite(
  gameId: string,
  isFavorite: boolean
): Promise<void> {
  return invoke<void>("set_game_favorite", { gameId, isFavorite });
}

export function setProfileAvatar(sourcePath: string): Promise<string> {
  return invoke<string>("set_profile_avatar", { sourcePath });
}

export function getAppResourceUsage(): Promise<AppResourceUsage> {
  return invoke<AppResourceUsage>("get_app_resource_usage");
}

export function setGameArtwork(
  gameId: string,
  assetType: "cover" | "hero",
  sourcePath: string
): Promise<void> {
  return invoke<void>("set_game_artwork", { gameId, assetType, sourcePath });
}

export function addLaunchTarget(input: {
  gameId: string;
  installationId?: string | null;
  label: string;
  executablePath: string;
  launchArgsPattern?: string | null;
}): Promise<GameLaunchTarget> {
  return invoke<GameLaunchTarget>("add_launch_target", { input });
}

export function toggleLaunchTarget(
  targetId: string,
  enabled: boolean
): Promise<void> {
  return invoke<void>("toggle_launch_target", { targetId, enabled });
}

export function deleteLaunchTarget(targetId: string): Promise<void> {
  return invoke<void>("delete_launch_target", { targetId });
}

export function syncLibrary(): Promise<LibrarySyncReport> {
  return invoke<LibrarySyncReport>("sync_library");
}

export function createCollection(
  name: string,
  description?: string
): Promise<Collection> {
  return invoke<Collection>("create_collection", { name, description });
}

export function deleteCollection(collectionId: string): Promise<void> {
  return invoke<void>("delete_collection", { collectionId });
}

export function setGlobalTrackingPaused(
  paused: boolean
): Promise<TrackerStatusSnapshot> {
  return invoke<TrackerStatusSnapshot>("set_global_tracking_paused", {
    paused,
  });
}

export function addPlaytimeAdjustment(
  gameId: string,
  deltaSeconds: number,
  reason: string
): Promise<void> {
  return invoke<void>("add_playtime_adjustment", {
    gameId,
    deltaSeconds,
    reason,
  });
}

export function discardSession(sessionId: string): Promise<void> {
  return invoke<void>("discard_session", { sessionId });
}

export function updateSessionDuration(
  sessionId: string,
  activeSeconds: number
): Promise<void> {
  return invoke<void>("update_session_duration", { sessionId, activeSeconds });
}

export function addProcessExclusion(
  pattern: string,
  matchType: string,
  reason?: string
): Promise<void> {
  return invoke<void>("add_process_exclusion", { pattern, matchType, reason });
}

export function removeProcessExclusion(id: number): Promise<void> {
  return invoke<void>("remove_process_exclusion", { id });
}

export function getAnalyticsReport(
  rangeKey: string,
  customStart?: string,
  customEnd?: string
): Promise<AnalyticsReport> {
  return invoke<AnalyticsReport>("get_analytics_report", {
    rangeKey,
    customStart,
    customEnd,
  });
}

export function updateLocalProfile(
  input: UpdateProfilePayload
): Promise<LocalProfile> {
  return invoke<LocalProfile>("update_local_profile", { input });
}

export function setAppSetting(key: string, value: string): Promise<void> {
  return invoke<void>("set_app_setting", { key, value });
}

export function probeRunningProcesses(): Promise<ProcessProbeResult> {
  return invoke<ProcessProbeResult>("probe_running_processes");
}

export function createDatabaseBackup(): Promise<string> {
  return invoke<string>("create_database_backup");
}

export function restoreDatabaseBackup(backupPath: string): Promise<void> {
  return invoke<void>("restore_database_backup", { backupPath });
}

export function exportLibraryData(format: "json" | "csv"): Promise<string> {
  return invoke<string>("export_library_data", { format });
}

export function pickNativePath(
  mode: "executable" | "directory" | "image" | "database"
): Promise<string | null> {
  return invoke<string | null>("pick_native_path", { mode });
}

export function subscribeTrackerUpdates(
  cb: (snap: TrackerStatusSnapshot) => void
): Promise<UnlistenFn> {
  return listen<TrackerStatusSnapshot>("tracker://update", (event) =>
    cb(event.payload)
  );
}

export function subscribeP2pUpdates(cb: () => void): Promise<UnlistenFn> {
  return listen("p2p://update", () => cb());
}

export function getSocialBootstrap(): Promise<SocialBootstrapPayload> {
  return invoke<SocialBootstrapPayload>("get_social_bootstrap");
}

export function setPeerUsername(
  username: string | null,
  discoverable: boolean
): Promise<PeerIdentityInfo> {
  return invoke<PeerIdentityInfo>("set_peer_username", {
    username,
    discoverable,
  });
}

export function generateFriendInvite(
  ttlHours?: number
): Promise<GeneratedInviteResult> {
  return invoke<GeneratedInviteResult>("generate_friend_invite", { ttlHours });
}

export function exportEncryptedIdentityBackup(
  passphrase: string
): Promise<string> {
  return invoke<string>("export_encrypted_identity_backup", { passphrase });
}

export function importEncryptedIdentityBackup(
  backupJson: string,
  passphrase: string
): Promise<PeerIdentityInfo> {
  return invoke<PeerIdentityInfo>("import_encrypted_identity_backup", {
    backupJson,
    passphrase,
  });
}

export function revokeIdentityDevice(deviceId: string): Promise<void> {
  return invoke<void>("revoke_identity_device", { deviceId });
}

export function setP2pEnabled(enabled: boolean): Promise<P2pNetworkStatus> {
  return invoke<P2pNetworkStatus>("set_p2p_enabled", { enabled });
}

export function getP2pStatus(): Promise<P2pNetworkStatus> {
  return invoke<P2pNetworkStatus>("get_p2p_status");
}

export function searchDhtUser(query: string): Promise<SignedDiscoveryRecord> {
  return invoke<SignedDiscoveryRecord>("search_dht_user", { query });
}

export function sendFriendRequest(
  targetInput: string,
  message?: string
): Promise<FriendRequestRecord> {
  return invoke<FriendRequestRecord>("send_friend_request", {
    targetInput,
    message,
  });
}

export function respondFriendRequest(
  requestId: string,
  accept: boolean
): Promise<void> {
  return invoke<void>("respond_friend_request", { requestId, accept });
}

export function removeFriend(peerId: string): Promise<void> {
  return invoke<void>("remove_friend", { peerId });
}

export function blockPeer(peerId: string, reason?: string): Promise<void> {
  return invoke<void>("block_peer", { peerId, reason });
}

export function unblockPeer(peerId: string): Promise<void> {
  return invoke<void>("unblock_peer", { peerId });
}

export function upsertSharingPermission(
  permission: SharingPermission
): Promise<void> {
  return invoke<void>("upsert_sharing_permission", { permission });
}

export function syncFriendNow(peerId: string): Promise<boolean> {
  return invoke<boolean>("sync_friend_now", { peerId });
}

export function compareWithFriend(
  peerId: string
): Promise<FriendComparisonResult> {
  return invoke<FriendComparisonResult>("compare_with_friend", { peerId });
}

export function getFriendsLeaderboard(): Promise<LeaderboardRow[]> {
  return invoke<LeaderboardRow[]>("get_friends_leaderboard");
}

export function createGamingCircle(
  name: string,
  description?: string,
  accentColor?: string
): Promise<GamingGroup> {
  return invoke<GamingGroup>("create_gaming_circle", {
    name,
    description,
    accentColor,
  });
}

export function inviteFriendToCircle(
  groupId: string,
  friendPeerId: string
): Promise<void> {
  return invoke<void>("invite_friend_to_circle", { groupId, friendPeerId });
}

export function joinGamingCircleInvite(
  inviteCode: string
): Promise<GamingGroup> {
  return invoke<GamingGroup>("join_gaming_circle_invite", { inviteCode });
}

export function removeCircleMember(
  groupId: string,
  memberPeerId: string
): Promise<void> {
  return invoke<void>("remove_circle_member", { groupId, memberPeerId });
}

export function leaveGamingCircle(groupId: string): Promise<void> {
  return invoke<void>("leave_gaming_circle", { groupId });
}

export function getCircleDashboard(groupId: string): Promise<GroupDashboard> {
  return invoke<GroupDashboard>("get_circle_dashboard", { groupId });
}

export function syncGamingCircle(groupId: string): Promise<void> {
  return invoke<void>("sync_gaming_circle", { groupId });
}

export function assetThumbUrl(localPath: string | null | undefined): string | null {
  const base = assetUrl(localPath);
  return base ? `${base}?thumb=1` : null;
}

export function assetUrl(localPath: string | null | undefined): string | null {
  if (!localPath) return null;
  const isWindows =
    typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
  const normalized = localPath.replace(/\\/g, "/");
  const encoded = normalized
    .split("/")
    .map((seg) => encodeURIComponent(seg))
    .join("/");
  return isWindows
    ? `http://ugcasset.localhost/${encoded.replace(/^\/+/, "")}`
    : `ugcasset://localhost${encoded.startsWith("/") ? encoded : `/${encoded}`}`;
}

export function formatDuration(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(safe / 3600);
  const minutes = Math.floor((safe % 3600) / 60);
  if (hours > 0) {
    return `${hours}h ${minutes}m`;
  }
  if (minutes > 0) {
    return `${minutes}m`;
  }
  return `${safe}s`;
}

export function formatLiveClock(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  return [h, m, s].map((v) => String(v).padStart(2, "0")).join(":");
}

export function formatDateShort(iso: string | null | undefined): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

export function formatSourceLabel(source: string): string {
  switch (source) {
    case "manual":
      return "Local";
    case "steam":
      return "Steam";
    case "epic":
      return "Epic";
    case "gog":
      return "GOG";
    case "heroic":
      return "Heroic";
    case "lutris":
      return "Lutris";
    case "emulator":
      return "Emulator";
    default:
      return "Other";
  }
}
