use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use walkdir::WalkDir;

use crate::engine;
use crate::models::{
    BackupStats, CleanupResult, ConflictRecord, LogEntry, Settings, SyncTask, TaskStatus,
};
use crate::state::AppState;

type AppStateRef<'a> = State<'a, Arc<AppState>>;

#[tauri::command]
pub fn list_tasks(state: AppStateRef<'_>) -> Result<Vec<SyncTask>, String> {
    Ok(state.config().tasks)
}

#[tauri::command]
pub fn get_settings(state: AppStateRef<'_>) -> Result<Settings, String> {
    Ok(state.config().settings)
}

#[tauri::command]
pub fn save_settings(settings: Settings, state: AppStateRef<'_>) -> Result<(), String> {
    let mut config = state.config();
    config.settings = settings;
    state.store.save_config(&config).map_err(|e| e.to_string())?;
    *state.config.lock().unwrap() = config;
    Ok(())
}

#[tauri::command]
pub fn get_statuses(state: AppStateRef<'_>) -> Result<Vec<TaskStatus>, String> {
    let statuses = state.statuses.lock().unwrap();
    Ok(statuses.values().cloned().collect())
}

#[tauri::command]
pub fn get_logs(state: AppStateRef<'_>) -> Result<Vec<LogEntry>, String> {
    Ok(state.logs.lock().unwrap().iter().cloned().collect())
}

#[tauri::command]
pub fn clear_logs(state: AppStateRef<'_>) -> Result<(), String> {
    state.logs.lock().unwrap().clear();
    Ok(())
}

#[tauri::command]
pub fn get_conflicts(state: AppStateRef<'_>) -> Result<Vec<ConflictRecord>, String> {
    Ok(state.conflicts.lock().unwrap().clone())
}

#[tauri::command]
pub fn delete_conflict(id: String, state: AppStateRef<'_>) -> Result<(), String> {
    let mut records = state.conflicts.lock().unwrap();
    records.retain(|record| record.id != id);
    let snapshot = records.clone();
    drop(records);
    state
        .store
        .save_conflicts(&snapshot)
        .map_err(|e| e.to_string())
}

/// 冲突备份保留天数：一键清理只删除超过这个天数的旧备份。
const BACKUP_RETENTION_DAYS: u64 = 7;

struct BackupFileEntry {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

fn backup_cutoff() -> SystemTime {
    SystemTime::now()
        .checked_sub(Duration::from_secs(BACKUP_RETENTION_DAYS * 24 * 3600))
        .unwrap_or_else(SystemTime::now)
}

fn is_expired(entry: &BackupFileEntry, cutoff: SystemTime) -> bool {
    // 拿不到修改时间时保守保留，避免误删。
    entry.modified.map(|time| time < cutoff).unwrap_or(false)
}

/// 只枚举备份根目录内的普通文件，不跟随符号链接，绝不触碰同步源目录。
fn scan_backups(root: &Path) -> Vec<BackupFileEntry> {
    if !root.exists() {
        return Vec::new();
    }
    WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some(BackupFileEntry {
                path: entry.into_path(),
                size: meta.len(),
                modified: meta.modified().ok(),
            })
        })
        .collect()
}

fn compute_stats(root: &Path) -> BackupStats {
    let entries = scan_backups(root);
    let cutoff = backup_cutoff();
    let expired: Vec<&BackupFileEntry> =
        entries.iter().filter(|entry| is_expired(entry, cutoff)).collect();
    BackupStats {
        root: root.to_string_lossy().into_owned(),
        exists: root.exists(),
        bytes: entries.iter().map(|entry| entry.size).sum(),
        files: entries.len() as u64,
        expired_bytes: expired.iter().map(|entry| entry.size).sum(),
        expired_files: expired.len() as u64,
        retention_days: BACKUP_RETENTION_DAYS,
    }
}

/// 删除文件后把空的时间戳/任务目录一并收掉，保留根目录本身。
fn prune_empty_dirs(root: &Path) {
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_dir() && entry.path() != root)
        .map(|entry| entry.into_path())
        .collect();
    dirs.sort_by(|a, b| b.components().count().cmp(&a.components().count()));
    for dir in dirs {
        let empty = fs::read_dir(&dir)
            .map(|mut items| items.next().is_none())
            .unwrap_or(false);
        if empty {
            let _ = fs::remove_dir(&dir);
        }
    }
}

fn remove_backup_files(root: &Path, all: bool) -> CleanupResult {
    let entries = scan_backups(root);
    let cutoff = backup_cutoff();
    let mut result = CleanupResult::default();
    for entry in entries {
        if !(all || is_expired(&entry, cutoff)) {
            continue;
        }
        match fs::remove_file(&entry.path) {
            Ok(()) => {
                result.deleted_files += 1;
                result.deleted_bytes += entry.size;
                result.deleted_paths
                    .push(entry.path.to_string_lossy().into_owned());
            }
            Err(_) => result.failed_files += 1,
        }
    }
    prune_empty_dirs(root);
    result
}

#[tauri::command]
pub fn get_backup_stats(state: AppStateRef<'_>) -> Result<BackupStats, String> {
    Ok(compute_stats(&state.store.backups_root()))
}

#[tauri::command]
pub fn cleanup_backups(all: bool, state: AppStateRef<'_>) -> Result<CleanupResult, String> {
    let backups_root = state.store.backups_root();
    let mut result = remove_backup_files(&backups_root, all);
    let removed_set: HashSet<PathBuf> = result
        .deleted_paths
        .iter()
        .map(PathBuf::from)
        .collect();
    let mut records = state.conflicts.lock().unwrap();
    let mut removed_ids = Vec::new();
    if all {
        removed_ids = records.iter().map(|record| record.id.clone()).collect();
        records.clear();
    } else {
        records.retain(|record| {
            let path = Path::new(&record.backup_path);
            // 备份文件已被删，或备份目录里根本不存在（例如手动删过）都视为失效记录。
            let hit = removed_set.contains(path)
                || (path.starts_with(&backups_root) && !path.exists());
            if hit {
                removed_ids.push(record.id.clone());
            }
            !hit
        });
    }
    let snapshot = records.clone();
    drop(records);
    state
        .store
        .save_conflicts(&snapshot)
        .map_err(|e| e.to_string())?;
    result.removed_records = removed_ids.len() as u64;
    result.removed_ids = removed_ids;
    Ok(result)
}

#[tauri::command]
pub async fn test_connection(
    local_path: String,
    remote_url: String,
    remote_path: String,
    username: String,
    password: String,
    accept_invalid_certs: bool,
) -> Result<usize, String> {
    let task = SyncTask {
        local_path,
        remote_url,
        remote_path,
        username,
        password,
        accept_invalid_certs,
        ..SyncTask::new()
    };
    engine::test_connection(&task)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_task(
    task: SyncTask,
    state: AppStateRef<'_>,
    app: AppHandle,
) -> Result<Vec<SyncTask>, String> {
    let mut config = state.config();
    match config.tasks.iter().position(|item| item.id == task.id) {
        Some(index) => config.tasks[index] = task.clone(),
        None => config.tasks.push(task.clone()),
    }
    state.store.save_config(&config).map_err(|e| e.to_string())?;
    *state.config.lock().unwrap() = config.clone();

    if task.enabled {
        engine::start_task(&task, &state, &app);
    } else {
        engine::stop_task(&task.id, &state);
    }

    Ok(config.tasks)
}

#[tauri::command]
pub fn delete_task(id: String, state: AppStateRef<'_>) -> Result<Vec<SyncTask>, String> {
    state.abort_task(&id);

    let mut config = state.config();
    config.tasks.retain(|task| task.id != id);
    state.store.save_config(&config).map_err(|e| e.to_string())?;
    *state.config.lock().unwrap() = config.clone();

    let mut baseline = state.baseline.lock().unwrap();
    baseline.tasks.remove(&id);
    let snapshot = baseline.clone();
    drop(baseline);
    state.store.save_baseline(&snapshot).map_err(|e| e.to_string())?;

    state.statuses.lock().unwrap().remove(&id);
    Ok(config.tasks)
}

#[tauri::command]
pub fn set_task_enabled(
    id: String,
    enabled: bool,
    state: AppStateRef<'_>,
    app: AppHandle,
) -> Result<Vec<SyncTask>, String> {
    let mut config = state.config();
    let task = config
        .tasks
        .iter_mut()
        .find(|task| task.id == id)
        .ok_or_else(|| "任务不存在".to_string())?;
    task.enabled = enabled;
    let updated = task.clone();
    state.store.save_config(&config).map_err(|e| e.to_string())?;
    *state.config.lock().unwrap() = config.clone();

    if enabled {
        engine::start_task(&updated, &state, &app);
    } else {
        engine::stop_task(&id, &state);
    }
    Ok(config.tasks)
}

#[tauri::command]
pub async fn sync_now(
    id: String,
    state: AppStateRef<'_>,
    app: AppHandle,
) -> Result<(), String> {
    let task = state
        .config()
        .tasks
        .into_iter()
        .find(|task| task.id == id)
        .ok_or_else(|| "任务不存在".to_string())?;
    let shared = (*state).clone();
    tauri::async_runtime::spawn(async move {
        let _ = engine::run_once(&task, &shared, &app).await;
    });
    Ok(())
}

#[tauri::command]
pub async fn sync_all(state: AppStateRef<'_>, app: AppHandle) -> Result<(), String> {
    let tasks: Vec<SyncTask> = state
        .config()
        .tasks
        .into_iter()
        .filter(|task| task.enabled)
        .collect();
    let shared = (*state).clone();
    tauri::async_runtime::spawn(async move {
        for task in tasks {
            let _ = engine::run_once(&task, &shared, &app).await;
        }
    });
    Ok(())
}

#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(format!("/select,{}", path))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        let target = std::path::Path::new(&path);
        let parent = target.parent().unwrap_or(target);
        Command::new("xdg-open")
            .arg(parent)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn app_info() -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "name": "FreeSync",
    }))
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_autostart(enabled: bool, app: AppHandle) -> Result<bool, String> {
    let manager = app.autolaunch();
    if enabled {
        manager.enable()
    } else {
        manager.disable()
    }
    .map_err(|e| e.to_string())?;
    manager.is_enabled().map_err(|e| e.to_string())
}

#[cfg(test)]
mod backup_tests {
    use super::*;
    use std::io::Write;

    fn temp_root() -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("freesync-backup-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(path: &Path, age_days: u64) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut file = fs::File::create(path).unwrap();
        file.write_all(b"backup-content").unwrap();
        if age_days > 0 {
            let time = SystemTime::now() - Duration::from_secs(age_days * 24 * 3600);
            file.set_times(fs::FileTimes::new().set_modified(time))
                .unwrap();
        }
    }

    #[test]
    fn stats_counts_all_and_expired_files() {
        let root = temp_root();
        write_file(&root.join("task-a/20260101-000000/old.txt"), 10);
        write_file(&root.join("task-a/20261209-000000/new.txt"), 0);
        let stats = compute_stats(&root);
        assert_eq!(stats.files, 2);
        assert_eq!(stats.bytes, 28);
        assert_eq!(stats.expired_files, 1);
        assert_eq!(stats.expired_bytes, 14);
        assert_eq!(stats.retention_days, 7);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_expired_keeps_recent_and_prunes_empty_dirs() {
        let root = temp_root();
        let old = root.join("task-a/20260101-000000/old.txt");
        let recent = root.join("task-a/20261209-000000/new.txt");
        write_file(&old, 10);
        write_file(&recent, 0);
        let result = remove_backup_files(&root, false);
        assert_eq!(result.deleted_files, 1);
        assert!(!old.exists());
        assert!(recent.exists());
        assert!(!old.parent().unwrap().exists());
        assert_eq!(result.deleted_paths.len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_all_removes_everything_but_keeps_root() {
        let root = temp_root();
        write_file(&root.join("task-a/20260101-000000/old.txt"), 10);
        write_file(&root.join("task-b/20261209-000000/new.txt"), 0);
        let result = remove_backup_files(&root, true);
        assert_eq!(result.deleted_files, 2);
        assert!(root.exists());
        assert_eq!(compute_stats(&root).files, 0);
        let _ = fs::remove_dir_all(&root);
    }
}
