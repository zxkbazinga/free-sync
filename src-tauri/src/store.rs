use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use uuid::Uuid;

use crate::models::{AppConfig, Baseline, ConflictRecord, ScheduleConfig};

/// 把旧版本的单一 mode 字段迁移为 direction + schedule.kind。
fn migrate_tasks(config: &mut AppConfig) -> bool {
    let mut changed = false;
    for task in &mut config.tasks {
        if let Some(mode) = task.legacy_mode.take() {
            let (direction, kind) = match mode.as_str() {
                "realtime" => ("oneWay", "realtime"),
                "scheduled" => ("oneWay", "interval"),
                "bidirectional" => ("twoWay", "interval"),
                _ => ("oneWay", "realtime"),
            };
            task.direction = direction.to_string();
            let schedule = task.schedule.get_or_insert_with(ScheduleConfig::default);
            schedule.kind = kind.to_string();
            changed = true;
        }
        let schedule = task.schedule.get_or_insert_with(ScheduleConfig::default);
        if !matches!(schedule.kind.as_str(), "realtime" | "interval" | "daily") {
            schedule.kind = "realtime".to_string();
            changed = true;
        }
        if schedule.kind == "interval" && schedule.minutes == 0 {
            schedule.minutes = 5;
            changed = true;
        }
    }
    changed
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let content = fs::read_to_string(path)?;
    Ok(serde_json::from_str::<T>(&content)?)
}

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new() -> Self {
        let root = dirs::data_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("FreeSync");
        Self { root }
    }

    fn config_path(&self) -> PathBuf {
        self.root.join("config.json")
    }

    fn baseline_path(&self) -> PathBuf {
        self.root.join("baseline.json")
    }

    fn conflicts_path(&self) -> PathBuf {
        self.root.join("conflicts.json")
    }

    pub fn backup_dir(&self, task_id: &str) -> PathBuf {
        self.root.join("backups").join(task_id)
    }

    /// 所有任务的备份根目录；统计与清理只允许操作这个目录内部。
    pub fn backups_root(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub fn load_config(&self) -> AppConfig {
        let path = self.config_path();
        if !path.exists() {
            return AppConfig::default();
        }
        match read_json::<AppConfig>(&path) {
            Ok(mut config) => {
                if migrate_tasks(&mut config) {
                    let _ = self.save_config(&config);
                }
                config
            }
            Err(err) => {
                eprintln!("读取配置失败（将使用默认配置）: {err:#}");
                AppConfig::default()
            }
        }
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<()> {
        self.atomic_write_json(&self.config_path(), config)
    }

    pub fn load_baseline(&self) -> Baseline {
        let path = self.baseline_path();
        if !path.exists() {
            return Baseline::default();
        }
        match read_json::<Baseline>(&path) {
            Ok(baseline) => baseline,
            Err(err) => {
                eprintln!("读取同步基线失败（将重新建立基线）: {err:#}");
                Baseline::default()
            }
        }
    }

    pub fn save_baseline(&self, baseline: &Baseline) -> Result<()> {
        self.atomic_write_json(&self.baseline_path(), baseline)
    }

    pub fn load_conflicts(&self) -> Vec<ConflictRecord> {
        let path = self.conflicts_path();
        if !path.exists() {
            return Vec::new();
        }
        match read_json::<Vec<ConflictRecord>>(&path) {
            Ok(records) => records,
            Err(err) => {
                eprintln!("读取冲突记录失败: {err:#}");
                Vec::new()
            }
        }
    }

    pub fn save_conflicts(&self, records: &[ConflictRecord]) -> Result<()> {
        self.atomic_write_json(&self.conflicts_path(), &records)
    }

    fn atomic_write_json<T: serde::Serialize>(&self, path: &Path, value: &T) -> Result<()> {
        fs::create_dir_all(path.parent().context("路径没有父目录")?)?;
        let tmp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
        let mut file = fs::File::create(&tmp).with_context(|| format!("创建 {:?} 失败", tmp))?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path).with_context(|| format!("写入 {:?} 失败", path))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::SyncTask;

    #[test]
    fn migrates_legacy_mode_to_direction_and_schedule() {
        let mut config = AppConfig::default();
        let mut task = SyncTask::new();
        task.legacy_mode = Some("bidirectional".to_string());
        config.tasks.push(task);

        assert!(migrate_tasks(&mut config));
        assert_eq!(config.tasks[0].direction, "twoWay");
        assert_eq!(
            config.tasks[0]
                .schedule
                .as_ref()
                .map(|schedule| schedule.kind.as_str()),
            Some("interval")
        );
        assert!(config.tasks[0].legacy_mode.is_none());
    }
}
