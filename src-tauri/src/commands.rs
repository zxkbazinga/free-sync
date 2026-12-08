use std::process::Command;
use std::sync::Arc;

use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::engine;
use crate::models::{ConflictRecord, LogEntry, Settings, SyncTask, TaskStatus};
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
