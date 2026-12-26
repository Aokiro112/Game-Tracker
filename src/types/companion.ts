export type CompletionStatus =
  | "unplayed"
  | "backlog"
  | "playing"
  | "completed"
  | "paused"
  | "dropped";

export type InstallSource =
  | "manual"
  | "steam"
  | "epic"
  | "gog"
  | "heroic"
  | "lutris"
  | "emulator"
  | "other";

export interface PlatformCapabilities {
  os: string;
  displayServer: string;
  processInspectionReady: boolean;
  idleDetectionSupported: boolean;
  notes: string | null;
}

export interface LibrarySummaryStats {
  totalGames: number;
  totalGamesPlayed: number;
  totalGamesUnplayed: number;
  totalCompletedGames: number;
  totalPlaytimeSeconds: number;
  totalSessions: number;
  averageSessionSeconds: number;
  longestSessionSeconds: number;
  activeSessionsCount: number;
  weeklyPlaytimeSeconds: number;
  monthlyPlaytimeSeconds: number;
}

export interface ActiveSessionInfo {
  sessionId: string;
  gameId: string;
  gameTitle: string;
  status: string;
  startedAtUtc: string;
  activeDurationSeconds: number;
  pauseDurationSeconds: number;
  trackedPidCount: number;
  installationSource: InstallSource;
}

export interface TrackerStatusSnapshot {
  trackingEnabled: boolean;
  globallyPaused: boolean;
  activeSessions: ActiveSessionInfo[];
}

export interface GameLibraryEntry {
  id: string;
  title: string;
  completionStatus: CompletionStatus;
  isFavorite: boolean;
  personalRating: number | null;
  primarySource: InstallSource;
  totalPlaytimeSeconds: number;
  sessionCount: number;
  lastPlayedUtc: string | null;
  coverPath: string | null;
  heroPath: string | null;
  dominantColor: string | null;
  genres: string[];
  tags: string[];
  collectionIds: string[];
  isRunning: boolean;
}

export interface GameRecord {
  id: string;
  title: string;
  sortTitle: string;
  description: string | null;
  developer: string | null;
  publisher: string | null;
  releaseDate: string | null;
  completionStatus: CompletionStatus;
  personalRating: number | null;
  personalNotes: string | null;
  playtimeGoalSeconds: number | null;
  completedAtUtc: string | null;
  isFavorite: boolean;
  isHidden: boolean;
  createdAtUtc: string;
  updatedAtUtc: string;
}

export interface GameInstallation {
  id: string;
  gameId: string;
  source: InstallSource;
  externalId: string | null;
  installDir: string;
  winePrefix: string | null;
  compatibilityTool: string | null;
  isPresent: boolean;
  discoveredAtUtc: string;
  lastVerifiedUtc: string | null;
}

export interface GameLaunchTarget {
  id: string;
  gameId: string;
  installationId: string | null;
  label: string;
  executablePath: string;
  executableName: string;
  launchArgsPattern: string | null;
  parentProcessHint: string | null;
  priority: number;
  isPrimary: boolean;
  isEnabled: boolean;
  createdAtUtc: string;
}

export interface GameAsset {
  id: string;
  gameId: string;
  assetType: string;
  localPath: string;
  source: string;
  dominantColor: string | null;
}

export interface PlaytimeAdjustment {
  id: string;
  gameId: string;
  sessionId: string | null;
  deltaSeconds: number;
  reason: string;
  createdAtUtc: string;
}

export interface GameDetails {
  game: GameRecord;
  installations: GameInstallation[];
  launchTargets: GameLaunchTarget[];
  sessions: PlaySession[];
  adjustments: PlaytimeAdjustment[];
  assets: GameAsset[];
  genres: string[];
  tags: string[];
  collectionIds: string[];
  totalPlaytimeSeconds: number;
  firstPlayedUtc: string | null;
  lastPlayedUtc: string | null;
  sessionCount: number;
  averageSessionSeconds: number;
  longestSessionSeconds: number;
}

export interface Collection {
  id: string;
  name: string;
  description: string | null;
  icon: string | null;
  color: string | null;
  sortOrder: number;
  gameCount: number;
}

export interface PlaySession {
  id: string;
  gameId: string;
  installationId: string | null;
  launchTargetId: string | null;
  startedAtUtc: string;
  endedAtUtc: string | null;
  lastHeartbeatUtc: string;
  durationSeconds: number;
  activeDurationSeconds: number;
  pauseDurationSeconds: number;
  installationSource: InstallSource;
  detectionMethod: string;
  status: string;
  recoveryNote: string | null;
}

export interface LocalProfile {
  displayName: string;
  avatarPath: string | null;
  bio: string | null;
  featuredGameIds: string[];
  cardTheme: string;
  updatedAtUtc: string;
}

export interface ProcessExclusion {
  id: number;
  pattern: string;
  matchType: string;
  reason: string | null;
  isSystemDefault: boolean;
}

export interface BootstrapPayload {
  platform: PlatformCapabilities;
  dbPath: string;
  recoveredSessionsOnBoot: number;
  summary: LibrarySummaryStats;
  tracker: TrackerStatusSnapshot;
  games: GameLibraryEntry[];
  collections: Collection[];
  recentSessions: PlaySession[];
  profile: LocalProfile;
  settings: Record<string, string>;
  exclusions: ProcessExclusion[];
}

export interface ProcessProbeResult {
  processCount: number;
  sampleNames: string[];
  probedAtUtc: string;
}

export interface AppResourceUsage {
  mainRssMb: number;
  mainPssMb: number;
  webviewRssMb: number;
  webviewPssMb: number;
  totalPssMb: number;
  childProcessCount: number;
}

export interface RegisterGamePayload {
  title: string;
  executablePath: string;
  source?: InstallSource;
  installDir?: string;
  launchArgsPattern?: string;
  completionStatus?: CompletionStatus;
  developer?: string;
  publisher?: string;
  description?: string;
}

export interface UpdateGamePayload {
  gameId: string;
  title: string;
  description: string | null;
  developer: string | null;
  publisher: string | null;
  releaseDate: string | null;
  completionStatus: CompletionStatus;
  personalRating: number | null;
  personalNotes: string | null;
  playtimeGoalSeconds: number | null;
  isFavorite: boolean;
  genres: string[];
  tags: string[];
  collectionIds: string[];
}

export interface UpdateProfilePayload {
  displayName: string;
  avatarPath: string | null;
  bio: string | null;
  featuredGameIds: string[];
  cardTheme: string;
}

export interface DailyPlayPoint {
  date: string;
  seconds: number;
  sessions: number;
}

export interface GameRankingEntry {
  gameId: string;
  title: string;
  coverPath: string | null;
  primarySource: InstallSource;
  totalSeconds: number;
  sessionCount: number;
  averageSessionSeconds: number;
  lastPlayedUtc: string | null;
}

export interface MasteryTierSummary {
  diamond: number;
  platinum: number;
  gold: number;
  silver: number;
  bronze: number;
}

export interface StreakStats {
  currentStreakDays: number;
  longestStreakDays: number;
  streakStartDate: string | null;
  streakEndDate: string | null;
}

export interface AnalyticsReport {
  rangeKey: string;
  rangeTotalSeconds: number;
  rangeSessions: number;
  rangeGamesPlayed: number;
  mostPlayedTitle: string | null;
  dailySeries: DailyPlayPoint[];
  heatmap90Days: DailyPlayPoint[];
  streaks: StreakStats;
  masteryTiers: MasteryTierSummary;
  topGamesByTime: GameRankingEntry[];
  topGamesByAvgSession: GameRankingEntry[];
  topGamesByFrequency: GameRankingEntry[];
  xpTotal: number;
  level: number;
  xpIntoLevel: number;
  xpForNextLevel: number;
}

export interface LibrarySyncReport {
  steamLibrariesChecked: number;
  gamesDiscovered: number;
  gamesUpdated: number;
  scanDirsChecked: number;
  standaloneDiscovered: number;
  notes: string[];
}
