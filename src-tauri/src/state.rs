use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use anyhow::{Context, Result};
use chrono::Utc;
use tauri::Emitter;
use crate::models::{
    AppConfig, Baseline, ConflictRecord, LogEntry, TaskStatus,
};
use crate::store::Store;

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub baseline: Mutex<Baseline>,
    pub statuses: Mutex<HashMap<String, TaskStatus>>,
    pub logs: Mutex<VecDeque<LogEntry>>,
    pub conflicts: Mutex<Vec<ConflictRecord>>,
    pub handles: Mutex<HashMap<String, Vec<tauri::async_runtime::JoinHandle<()>>>>,
    pub store: Store,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            config: Mutex::new(AppConfig::default()),
            baseline: Mutex::new(Baseline::default()),
            statuses: Mutex::new(HashMap::new()),
            logs: Mutex::new(VecDeque::new()),
            conflicts: Mutex::new(Vec::new()),
            handles: Mutex::new(HashMap::new()),
            store: Store::new(),
        }
    }

    pub fn initialize(&self) {
        let config = self.store.load_config();
        let baseline = self.store.load_baseline();
        let conflicts = self.store.load_conflicts();
        let retention = config.settings.log_retention.max(1);
        let mut statuses = self.statuses.lock().unwrap();
        for task in &config.tasks {
            let mut status = TaskStatus::new(&task.id);
            status.state = if task.enabled { "idle" } else { "disabled" }.to_string();
            statuses.insert(task.id.clone(), status);
        }
        drop(statuses);

        let mut logs = self.logs.lock().unwrap();
        logs.truncate(retention);
        drop(logs);

        *self.config.lock().unwrap() = config;
        *self.baseline.lock().unwrap() = baseline;
        *self.conflicts.lock().unwrap() = conflicts;
    }

    pub fn config(&self) -> AppConfig {
        self.config.lock().unwrap().clone()
    }

    pub fn patch_status(&self, id: &str, patch: impl FnOnce(&mut TaskStatus)) {
        let updated = {
            let mut map = self.statuses.lock().unwrap();
            let status = map.entry(id.to_string()).or_insert_with(|| TaskStatus::new(id));
            patch(status);
            status.clone()
        };
        let _ = APP_HANDLE.get().map(|app| app.emit("freesync://status", updated));
    }

    pub fn log(&self, app: &tauri::AppHandle, entry: LogEntry) {
        let retention = self.config.lock().unwrap().settings.log_retention.max(1);
        let mut logs = self.logs.lock().unwrap();
        logs.push_front(entry.clone());
        logs.truncate(retention);
        drop(logs);
        let _ = app.emit("freesync://log", entry);
    }

    pub fn add_conflict(&self, record: ConflictRecord) {
        let mut records = self.conflicts.lock().unwrap();
        records.insert(0, record.clone());
        let snapshot = records.clone();
        drop(records);
        let _ = self.store.save_conflicts(&snapshot);
        if let Some(app) = APP_HANDLE.get() {
            let _ = app.emit("freesync://conflict", record);
        }
    }

    pub fn abort_task(&self, id: &str) {
        if let Some(handles) = self.handles.lock().unwrap().remove(id) {
            for handle in handles {
                handle.abort();
            }
        }
    }

    pub fn keep_handles(
        &self,
        id: &str,
        handles: Vec<tauri::async_runtime::JoinHandle<()>>,
    ) {
        self.handles.lock().unwrap().insert(id.to_string(), handles);
    }
}

/// 全局 AppHandle，便于引擎在非命令上下文中推送事件。
pub static APP_HANDLE: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

pub fn init_app_handle(app: &tauri::AppHandle) {
    let _ = APP_HANDLE.set(app.clone());
}

pub fn system_time_millis(time: SystemTime) -> i64 {
    chrono::DateTime::<Utc>::from(time).timestamp_millis()
}

/// 把文件复制到备份目录，保留相对路径。
pub fn backup_file(source: &Path, backup_root: &Path, relative: &str) -> Result<PathBuf> {
    let target = backup_root.join(relative);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).with_context(|| format!("创建备份目录 {:?} 失败", parent))?;
    }
    if source.is_dir() {
        fs::create_dir_all(&target)?;
        return Ok(target);
    }
    fs::copy(source, &target)
        .with_context(|| format!("备份 {:?} 到 {:?} 失败", source, target))?;
    Ok(target)
}

pub fn backup_bytes(data: &[u8], backup_root: &Path, relative: &str) -> Result<PathBuf> {
    let target = backup_root.join(relative);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).with_context(|| format!("创建备份目录 {:?} 失败", parent))?;
    }
    fs::write(&target, data).with_context(|| format!("写入备份 {:?} 失败", target))?;
    Ok(target)
}
