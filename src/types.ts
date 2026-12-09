export interface ScheduleConfig {
  kind: "realtime" | "interval" | "daily";
  minutes: number;
  time: string;
}

export interface SyncTask {
  id: string;
  name: string;
  localPath: string;
  remoteUrl: string;
  remotePath: string;
  username: string;
  password: string;
  direction: "oneWay" | "twoWay";
  schedule: ScheduleConfig | null;
  exclude: string[];
  syncDeletions: boolean;
  acceptInvalidCerts: boolean;
  enabled: boolean;
  createdAt: number;
}

export interface TaskStatus {
  id: string;
  state: "idle" | "watching" | "scheduled" | "syncing" | "error" | "disabled";
  lastSync: number | null;
  lastError: string | null;
  progress: number;
  currentFile: string;
  /** 当前传输速率（字节/秒） */
  speedBps: number;
  /** 本轮已传输字节 */
  bytesDone: number;
  /** 本轮预计传输总字节 */
  bytesTotal: number;
}

export interface LogEntry {
  id: string;
  taskId: string | null;
  taskName: string;
  level: "info" | "success" | "warn" | "error";
  message: string;
  detail: string | null;
  timestamp: number;
}

export interface ConflictRecord {
  id: string;
  taskId: string;
  taskName: string;
  path: string;
  action: "localWins" | "remoteWins" | "remoteDeleted" | "localDeleted";
  backupPath: string;
  timestamp: number;
}

export interface Settings {
  closeToTray: boolean;
  theme: "system" | "light" | "dark";
  notifications: boolean;
  logRetention: number;
}

export interface BackupStats {
  root: string;
  exists: boolean;
  bytes: number;
  files: number;
  expiredBytes: number;
  expiredFiles: number;
  retentionDays: number;
}

export interface CleanupResult {
  deletedFiles: number;
  deletedBytes: number;
  failedFiles: number;
  removedRecords: number;
  removedIds: string[];
}

export type ViewKey = "overview" | "tasks" | "activity" | "conflicts" | "settings";
