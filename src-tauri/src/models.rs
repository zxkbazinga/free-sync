use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

fn default_true() -> bool {
    true
}
fn default_minutes() -> u64 {
    5
}
fn default_direction() -> String {
    "oneWay".to_string()
}
fn default_schedule_kind() -> String {
    "realtime".to_string()
}
fn default_time() -> String {
    "02:00".to_string()
}
fn default_theme() -> String {
    "system".to_string()
}
fn default_retention() -> usize {
    500
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleConfig {
    /// "realtime" | "interval" | "daily"
    #[serde(default = "default_schedule_kind")]
    pub kind: String,
    #[serde(default = "default_minutes")]
    pub minutes: u64,
    #[serde(default = "default_time")]
    pub time: String,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            kind: default_schedule_kind(),
            minutes: default_minutes(),
            time: default_time(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTask {
    pub id: String,
    pub name: String,
    pub local_path: String,
    pub remote_url: String,
    pub remote_path: String,
    pub username: String,
    pub password: String,
    /// "oneWay"（本地 → NAS）或 "twoWay"（两端互相同步）
    #[serde(default = "default_direction")]
    pub direction: String,
    /// 同步时机：实时 / 每 N 分钟 / 每天 HH:MM
    #[serde(default)]
    pub schedule: Option<ScheduleConfig>,
    /// 兼容旧版本配置中的 mode 字段，加载后迁移到 direction + schedule。
    #[serde(default, rename = "mode", skip_serializing_if = "Option::is_none")]
    pub legacy_mode: Option<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub sync_deletions: bool,
    #[serde(default)]
    pub accept_invalid_certs: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub created_at: i64,
}

impl SyncTask {
    pub fn new() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: "未命名任务".to_string(),
            local_path: String::new(),
            remote_url: String::new(),
            remote_path: String::new(),
            username: String::new(),
            password: String::new(),
            direction: default_direction(),
            schedule: Some(ScheduleConfig::default()),
            legacy_mode: None,
            exclude: Vec::new(),
            sync_deletions: false,
            accept_invalid_certs: false,
            enabled: true,
            created_at: Utc::now().timestamp_millis(),
        }
    }

    pub fn is_two_way(&self) -> bool {
        self.direction == "twoWay"
    }

    pub fn is_realtime(&self) -> bool {
        self.schedule
            .as_ref()
            .map(|schedule| schedule.kind == "realtime")
            .unwrap_or(true)
    }

}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_true")]
    pub notifications: bool,
    #[serde(default = "default_retention")]
    pub log_retention: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            theme: default_theme(),
            notifications: true,
            log_retention: default_retention(),
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub tasks: Vec<SyncTask>,
    #[serde(default)]
    pub settings: Settings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStatus {
    pub id: String,
    /// idle | watching | scheduled | syncing | error | disabled
    pub state: String,
    pub last_sync: Option<i64>,
    pub last_error: Option<String>,
    pub progress: f64,
    pub current_file: String,
    /// 当前传输速率（字节/秒），空闲时为 0。
    #[serde(default)]
    pub speed_bps: f64,
    /// 本轮已传输的字节数。
    #[serde(default)]
    pub bytes_done: u64,
    /// 本轮预计传输的总字节数，0 表示没有需要传输的文件。
    #[serde(default)]
    pub bytes_total: u64,
}

impl TaskStatus {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            state: "idle".to_string(),
            last_sync: None,
            last_error: None,
            progress: 0.0,
            current_file: String::new(),
            speed_bps: 0.0,
            bytes_done: 0,
            bytes_total: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: String,
    pub task_id: Option<String>,
    pub task_name: String,
    /// info | success | warn | error
    pub level: String,
    pub message: String,
    pub detail: Option<String>,
    pub timestamp: i64,
}

impl LogEntry {
    pub fn new(
        task_id: Option<&str>,
        task_name: &str,
        level: &str,
        message: impl Into<String>,
        detail: Option<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            task_id: task_id.map(str::to_string),
            task_name: task_name.to_string(),
            level: level.to_string(),
            message: message.into(),
            detail,
            timestamp: Utc::now().timestamp_millis(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictRecord {
    pub id: String,
    pub task_id: String,
    pub task_name: String,
    pub path: String,
    /// remoteWins | localWins | remoteDeleted | localDeleted
    pub action: String,
    pub backup_path: String,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineFile {
    pub size: u64,
    pub local_mtime: i64,
    pub remote_mtime: i64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskBaseline {
    pub files: std::collections::HashMap<String, BaselineFile>,
    pub updated_at: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Baseline {
    pub tasks: std::collections::HashMap<String, TaskBaseline>,
}

/// 本地冲突备份目录的占用情况。备份只写本机，不上传 NAS。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStats {
    pub root: String,
    pub exists: bool,
    pub bytes: u64,
    pub files: u64,
    pub expired_bytes: u64,
    pub expired_files: u64,
    pub retention_days: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub deleted_files: u64,
    pub deleted_bytes: u64,
    pub failed_files: u64,
    pub removed_records: u64,
    pub removed_ids: Vec<String>,
    /// 实际删掉的备份文件路径，仅供后端同步失效的冲突记录，不下发前端。
    #[serde(skip)]
    pub deleted_paths: Vec<String>,
}
