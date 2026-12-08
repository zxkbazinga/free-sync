use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use uuid::Uuid;

use crate::models::{AppConfig, Baseline, ConflictRecord};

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

    pub fn load_config(&self) -> AppConfig {
        let path = self.config_path();
        if !path.exists() {
            return AppConfig::default();
        }
        match read_json::<AppConfig>(&path) {
            Ok(config) => config,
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
