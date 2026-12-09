import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  BackupStats,
  CleanupResult,
  ConflictRecord,
  LogEntry,
  Settings,
  SyncTask,
  TaskStatus,
} from "../types";

export const api = {
  listTasks: () => invoke<SyncTask[]>("list_tasks"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) =>
    invoke<void>("save_settings", { settings }),
  getStatuses: () => invoke<TaskStatus[]>("get_statuses"),
  getLogs: () => invoke<LogEntry[]>("get_logs"),
  clearLogs: () => invoke<void>("clear_logs"),
  getConflicts: () => invoke<ConflictRecord[]>("get_conflicts"),
  deleteConflict: (id: string) => invoke<void>("delete_conflict", { id }),
  getBackupStats: () => invoke<BackupStats>("get_backup_stats"),
  cleanupBackups: (all: boolean) =>
    invoke<CleanupResult>("cleanup_backups", { all }),
  saveTask: (task: SyncTask) => invoke<SyncTask[]>("save_task", { task }),
  deleteTask: (id: string) => invoke<SyncTask[]>("delete_task", { id }),
  setTaskEnabled: (id: string, enabled: boolean) =>
    invoke<SyncTask[]>("set_task_enabled", { id, enabled }),
  syncNow: (id: string) => invoke<void>("sync_now", { id }),
  syncAll: () => invoke<void>("sync_all"),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  appInfo: () => invoke<{ name: string; version: string }>("app_info"),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) =>
    invoke<boolean>("set_autostart", { enabled }),
  testConnection: (params: {
    localPath: string;
    remoteUrl: string;
    remotePath: string;
    username: string;
    password: string;
    acceptInvalidCerts: boolean;
  }) => invoke<number>("test_connection", params),
};

export const events = {
  onStatus: (handler: (status: TaskStatus) => void) =>
    listen<TaskStatus>("freesync://status", (event) => handler(event.payload)),
  onLog: (handler: (log: LogEntry) => void) =>
    listen<LogEntry>("freesync://log", (event) => handler(event.payload)),
  onConflict: (handler: (record: ConflictRecord) => void) =>
    listen<ConflictRecord>("freesync://conflict", (event) =>
      handler(event.payload),
    ),
};
