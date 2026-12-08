use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::{Local, Utc};
use globset::{Glob, GlobSetBuilder};
use notify::{RecursiveMode, Watcher};
use tauri::AppHandle;
use tokio::sync::mpsc;

use crate::models::{
    BaselineFile, ConflictRecord, LogEntry, ScheduleConfig, SyncTask, TaskBaseline,
};
use crate::state::{backup_bytes, backup_file, system_time_millis, AppState};
use crate::webdav::{DavEntry, WebDavClient};

/// 两端修改时间差在这个范围内且大小相同，视为同一份文件。
const MTIME_TOLERANCE_MS: i64 = 2500;

#[derive(Clone, Debug)]
struct LocalEntry {
    abs: PathBuf,
    is_dir: bool,
    size: u64,
    modified: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Skip,
    UploadLocal,
    DownloadRemote,
    DeleteLocal,
    DeleteRemote,
    CreateRemoteDir,
    CreateLocalDir,
}

pub fn start_all(app: &AppHandle, state: &Arc<AppState>) {
    let config = state.config();
    for task in config.tasks {
        if task.enabled {
            start_task(&task, state, app);
        }
    }
}

pub fn start_task(task: &SyncTask, state: &Arc<AppState>, app: &AppHandle) {
    state.abort_task(&task.id);
    let initial_state = if task.is_realtime() {
        "watching"
    } else {
        "scheduled"
    };
    state.patch_status(&task.id, |s| {
        s.state = initial_state.to_string();
        s.last_error = None;
    });

    let mut handles = Vec::new();

    // 启动后立即做一次全量对齐，保证已有文件被纳入同步。
    let (t, s, a) = (task.clone(), state.clone(), app.clone());
    handles.push(tauri::async_runtime::spawn(async move {
        if let Err(err) = run_once(&t, &s, &a).await {
            report_error(&t, &s, &a, &err);
        }
    }));

    if task.is_realtime() {
        let (tx, rx) = mpsc::unbounded_channel::<()>();
        let watch_root = PathBuf::from(&task.local_path);
        match notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
            if let Ok(event) = result {
                if event.kind.is_access() {
                    return;
                }
                let _ = tx.send(());
            }
        }) {
            Ok(mut watcher) => {
                if let Err(err) = watcher.watch(&watch_root, RecursiveMode::Recursive) {
                    state.log(
                        app,
                        LogEntry::new(
                            Some(&task.id),
                            &task.name,
                            "error",
                            "无法监听本地文件夹",
                            Some(err.to_string()),
                        ),
                    );
                    state.patch_status(&task.id, |s| {
                        s.state = "error".to_string();
                        s.last_error = Some(err.to_string());
                    });
                } else {
                    // watcher 必须保持在任务内才不会被 drop。
                    handles.push(tauri::async_runtime::spawn(async move {
                        let _watcher = watcher;
                        std::future::pending::<()>().await;
                    }));

                    let (t, s, a) = (task.clone(), state.clone(), app.clone());
                    handles.push(tauri::async_runtime::spawn(async move {
                        debounce_loop(rx, &t, &s, &a).await;
                    }));
                }
            }
            Err(err) => {
                state.log(
                    app,
                    LogEntry::new(
                        Some(&task.id),
                        &task.name,
                        "error",
                        "创建文件监听器失败",
                        Some(err.to_string()),
                    ),
                );
            }
        }

        // 双向实时：本地监听负责即时上传，远端轮询负责发现 NAS 侧的变化。
        if task.is_two_way() {
            let (t, s, a) = (task.clone(), state.clone(), app.clone());
            handles.push(tauri::async_runtime::spawn(async move {
                remote_poll_loop(&t, &s, &a).await;
            }));
        }
    } else {
        let (t, s, a) = (task.clone(), state.clone(), app.clone());
        handles.push(tauri::async_runtime::spawn(async move {
            schedule_loop(&t, &s, &a).await;
        }));
    }

    state.keep_handles(&task.id, handles);
}

pub fn stop_task(id: &str, state: &Arc<AppState>) {
    state.abort_task(id);
    state.patch_status(id, |s| {
        s.state = "disabled".to_string();
        s.current_file.clear();
    });
}

async fn debounce_loop(
    mut rx: mpsc::UnboundedReceiver<()>,
    task: &SyncTask,
    state: &Arc<AppState>,
    app: &AppHandle,
) {
    while rx.recv().await.is_some() {
        // 合并 900ms 内的连续事件，避免一次保存触发多次同步。
        loop {
            match tokio::time::timeout(Duration::from_millis(900), rx.recv()).await {
                Ok(Some(_)) => continue,
                Ok(None) => return,
                Err(_) => break,
            }
        }
        if let Err(err) = run_once(task, state, app).await {
            report_error(task, state, app, &err);
        }
    }
}

/// 双向实时模式下轮询远端变化；本地变化仍由 notify 即时触发。
async fn remote_poll_loop(task: &SyncTask, state: &Arc<AppState>, app: &AppHandle) {
    let mut ticker = tokio::time::interval(Duration::from_secs(30));
    ticker.tick().await; // 启动时 already 有一次全量对齐，跳过首个立即 tick。
    loop {
        ticker.tick().await;
        if let Err(err) = run_once(task, state, app).await {
            report_error(task, state, app, &err);
        }
    }
}

async fn schedule_loop(task: &SyncTask, state: &Arc<AppState>, app: &AppHandle) {
    let mut last_run = Utc::now().timestamp_millis();
    let mut last_day = Local::now().format("%Y-%m-%d").to_string();

    loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        let now = Local::now();
        let should_run = match &task.schedule {
            Some(ScheduleConfig { kind, minutes, .. }) if kind == "interval" => {
                now.timestamp_millis() - last_run >= (*minutes).max(1) as i64 * 60_000
            }
            Some(ScheduleConfig { kind, time, .. }) if kind == "daily" => {
                let today = now.format("%Y-%m-%d").to_string();
                today != last_day && now.format("%H:%M").to_string() == *time
            }
            _ => false,
        };

        if should_run {
            last_run = now.timestamp_millis();
            last_day = now.format("%Y-%m-%d").to_string();
            if let Err(err) = run_once(task, state, app).await {
                report_error(task, state, app, &err);
            }
        }
    }
}

pub async fn run_once(task: &SyncTask, state: &Arc<AppState>, app: &AppHandle) -> Result<()> {
    state.patch_status(&task.id, |s| {
        s.state = "syncing".to_string();
        s.progress = 0.0;
        s.last_error = None;
    });
    let started = Utc::now().timestamp_millis();
    let result = sync_task(task, state, app).await;

    match &result {
        Ok(count) => {
            let idle_state = if task.is_realtime() {
                "watching"
            } else {
                "scheduled"
            };
            state.patch_status(&task.id, |s| {
                s.state = idle_state.to_string();
                s.last_sync = Some(Utc::now().timestamp_millis());
                s.progress = 1.0;
                s.current_file.clear();
            });
            state.log(
                app,
                LogEntry::new(
                    Some(&task.id),
                    &task.name,
                    "success",
                    format!("同步完成，处理 {count} 个变更"),
                    Some(format!(
                        "耗时 {} ms",
                        Utc::now().timestamp_millis() - started
                    )),
                ),
            );
        }
        Err(err) => report_error(task, state, app, err),
    }
    result.map(|_| ())
}

fn report_error(task: &SyncTask, state: &Arc<AppState>, app: &AppHandle, err: &anyhow::Error) {
    state.patch_status(&task.id, |s| {
        s.state = "error".to_string();
        s.last_error = Some(err.to_string());
    });
    state.log(
        app,
        LogEntry::new(
            Some(&task.id),
            &task.name,
            "error",
            "同步失败",
            Some(err.to_string()),
        ),
    );
}

fn new_client(task: &SyncTask) -> Result<WebDavClient> {
    WebDavClient::new(
        &task.remote_url,
        &task.remote_path,
        &task.username,
        &task.password,
        task.accept_invalid_certs,
    )
}

fn local_snapshot(task: &SyncTask) -> Result<HashMap<String, LocalEntry>> {
    let root = PathBuf::from(&task.local_path);
    if !root.exists() {
        fs::create_dir_all(&root).with_context(|| format!("创建本地目录 {:?} 失败", root))?;
    }

    let mut builder = GlobSetBuilder::new();
    for pattern in &task.exclude {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            continue;
        }
        if let Ok(glob) = Glob::new(pattern) {
            builder.add(glob);
        }
        if !pattern.starts_with("**/") {
            if let Ok(glob) = Glob::new(&format!("**/{pattern}")) {
                builder.add(glob);
            }
        }
    }
    let excludes = builder.build()?;

    let mut snapshot = HashMap::new();
    for item in walkdir::WalkDir::new(&root).min_depth(1).follow_links(false) {
        let item = item?;
        let rel = item
            .path()
            .strip_prefix(&root)?
            .to_string_lossy()
            .replace('\\', "/");
        if excludes.is_match(&rel) {
            continue;
        }
        let metadata = item.metadata()?;
        let modified = metadata
            .modified()
            .map(system_time_millis)
            .unwrap_or_else(|_| Utc::now().timestamp_millis());
        snapshot.insert(
            rel.clone(),
            LocalEntry {
                abs: item.path().to_path_buf(),
                is_dir: item.file_type().is_dir(),
                size: metadata.len(),
                modified,
            },
        );
    }
    Ok(snapshot)
}

async fn remote_snapshot(client: &WebDavClient) -> Result<HashMap<String, DavEntry>> {
    let entries = client.list_recursive("").await?;
    Ok(entries
        .into_iter()
        .map(|entry| (entry.path.clone(), entry))
        .collect())
}

fn decide(
    local: Option<&LocalEntry>,
    remote: Option<&DavEntry>,
    previous: Option<&BaselineFile>,
    bidirectional: bool,
    sync_deletions: bool,
) -> Action {
    match (local, remote) {
        (None, None) => Action::Skip,
        (Some(l), Some(r)) => {
            if l.is_dir && r.is_dir {
                return Action::Skip;
            }
            if l.is_dir || r.is_dir {
                return Action::Skip; // 类型冲突：保留双方，避免误删
            }
            let diff = l.modified - r.modified.unwrap_or(l.modified);
            if l.size == r.size && diff.abs() <= MTIME_TOLERANCE_MS {
                Action::Skip
            } else if diff > MTIME_TOLERANCE_MS {
                Action::UploadLocal
            } else if diff < -MTIME_TOLERANCE_MS {
                if bidirectional {
                    Action::DownloadRemote
                } else {
                    Action::UploadLocal
                }
            } else {
                // 大小不同但时间接近：本地优先，并保留远端备份
                Action::UploadLocal
            }
        }
        (Some(l), None) => {
            if bidirectional
                && sync_deletions
                && previous.is_some()
                && l.modified <= previous.unwrap().local_mtime + MTIME_TOLERANCE_MS
            {
                Action::DeleteLocal
            } else if l.is_dir {
                Action::CreateRemoteDir
            } else {
                Action::UploadLocal
            }
        }
        (None, Some(r)) => {
            if let Some(previous) = previous {
                if sync_deletions
                    && r.modified
                        .map(|mtime| mtime <= previous.remote_mtime + MTIME_TOLERANCE_MS)
                        .unwrap_or(false)
                {
                    return Action::DeleteRemote;
                }
            }
            if bidirectional {
                if r.is_dir {
                    Action::CreateLocalDir
                } else {
                    Action::DownloadRemote
                }
            } else {
                Action::Skip
            }
        }
    }
}

async fn sync_task(task: &SyncTask, state: &Arc<AppState>, app: &AppHandle) -> Result<usize> {
    let local = local_snapshot(task)?;
    let client = new_client(task)?;
    let remote = remote_snapshot(&client).await?;

    let previous = state
        .baseline
        .lock()
        .unwrap()
        .tasks
        .get(&task.id)
        .cloned()
        .unwrap_or_default();

    let mut keys: HashSet<String> = HashSet::new();
    keys.extend(local.keys().cloned());
    keys.extend(remote.keys().cloned());
    keys.extend(previous.files.keys().cloned());

    let backup_root = state
        .store
        .backup_dir(&task.id)
        .join(Local::now().format("%Y%m%d-%H%M%S").to_string());

    let bidirectional = task.is_two_way();
    let mut decisions: Vec<(String, Action)> = keys
        .into_iter()
        .map(|rel| {
            let action = decide(
                local.get(&rel),
                remote.get(&rel),
                previous.files.get(&rel),
                bidirectional,
                task.sync_deletions,
            );
            (rel, action)
        })
        .collect();

    let changes_count = decisions
        .iter()
        .filter(|(_, action)| *action != Action::Skip)
        .count();

    // 先处理新增/更新（父目录在前），再处理删除（子文件在前）。
    decisions.sort_by(|a, b| {
        let da = a.0.matches('/').count();
        let db = b.0.matches('/').count();
        da.cmp(&db)
    });
    let mut deletes: Vec<(String, Action)> = decisions
        .iter()
        .filter(|(_, a)| matches!(a, Action::DeleteLocal | Action::DeleteRemote))
        .cloned()
        .collect();
    deletes.reverse();
    decisions.retain(|(_, a)| !matches!(a, Action::DeleteLocal | Action::DeleteRemote));

    let total = (decisions.len() + deletes.len()).max(1);
    let mut processed = 0usize;
    let mut next = TaskBaseline {
        files: HashMap::new(),
        updated_at: Utc::now().timestamp_millis(),
    };

    for (rel, action) in decisions.iter().chain(deletes.iter()) {
        processed += 1;
        let mut baseline_set = false;
        state.patch_status(&task.id, |s| {
            s.progress = processed as f64 / total as f64;
            s.current_file = rel.clone();
        });

        let l = local.get(rel);
        let r = remote.get(rel);

        match action {
            Action::Skip => {}
            Action::CreateRemoteDir => {
                client.create_dir(rel).await?;
                log_change(task, state, app, "info", "创建远端目录", rel);
            }
            Action::CreateLocalDir => {
                fs::create_dir_all(PathBuf::from(&task.local_path).join(rel))?;
                log_change(task, state, app, "info", "创建本地目录", rel);
            }
            Action::UploadLocal => {
                let source = match l {
                    Some(entry) => entry,
                    None => continue,
                };
                let mut synced_mtime = source.modified;
                if source.is_dir {
                    client.create_dir(rel).await?;
                } else {
                    if let Some(remote_entry) = r {
                        if !remote_entry.is_dir {
                            let old = client.download(rel).await?;
                            let backed = backup_bytes(&old, &backup_root, rel)?;
                            add_conflict(task, state, app, rel, "localWins", backed);
                        }
                    }
                    let data = fs::read(&source.abs)
                        .with_context(|| format!("读取本地文件 {:?} 失败", source.abs))?;
                    client.upload(rel, &data).await?;
                    // WebDAV PUT 的时间戳由服务器决定，读取回来并对齐本地，
                    // 否则下一轮双向同步会把刚上传的文件误判为「远端更新」。
                    if let Ok(Some(server_mtime)) = client.last_modified(rel).await {
                        if let Some(datetime) =
                            chrono::DateTime::<Utc>::from_timestamp_millis(server_mtime)
                        {
                            let times =
                                std::fs::FileTimes::new().set_modified(datetime.into());
                            if std::fs::set_times(&source.abs, times).is_ok() {
                                synced_mtime = server_mtime;
                            }
                        }
                    }
                    log_change(task, state, app, "info", "上传", rel);
                }
                next.files.insert(
                    rel.clone(),
                    BaselineFile {
                        size: source.size,
                        local_mtime: synced_mtime,
                        remote_mtime: synced_mtime,
                        is_dir: source.is_dir,
                    },
                );
                baseline_set = true;
            }
            Action::DownloadRemote => {
                let source = match r {
                    Some(entry) => entry,
                    None => continue,
                };
                let target = PathBuf::from(&task.local_path).join(rel);
                if source.is_dir {
                    fs::create_dir_all(&target)?;
                } else {
                    if let Some(local_entry) = l {
                        if !local_entry.is_dir && target.exists() {
                            let backed = backup_file(&target, &backup_root, rel)?;
                            add_conflict(task, state, app, rel, "remoteWins", backed);
                        }
                    }
                    let data = client.download(rel).await?;
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&target, &data)
                        .with_context(|| format!("写入本地文件 {:?} 失败", target))?;
                    if let Some(mtime) = source.modified {
                        if let Some(datetime) = chrono::DateTime::<Utc>::from_timestamp_millis(mtime)
                        {
                            let times = std::fs::FileTimes::new().set_modified(datetime.into());
                            let _ = std::fs::set_times(&target, times);
                        }
                    }
                    log_change(task, state, app, "info", "下载", rel);
                }
                next.files.insert(
                    rel.clone(),
                    BaselineFile {
                        size: source.size,
                        local_mtime: source.modified.unwrap_or(0),
                        remote_mtime: source.modified.unwrap_or(0),
                        is_dir: source.is_dir,
                    },
                );
                baseline_set = true;
            }
            Action::DeleteLocal => {
                let source = match l {
                    Some(entry) => entry,
                    None => continue,
                };
                if source.is_dir {
                    // 目录删除风险较高，仅跳过并在日志中提示。
                    log_change(task, state, app, "warn", "跳过远端目录删除", rel);
                    insert_baseline(&mut next, rel, l, r);
                    continue;
                }
                let backed = backup_file(&source.abs, &backup_root, rel)?;
                fs::remove_file(&source.abs)
                    .with_context(|| format!("删除本地文件 {:?} 失败", source.abs))?;
                add_conflict(task, state, app, rel, "remoteDeleted", backed);
                log_change(task, state, app, "warn", "远端已删除，本地文件已移除（有备份）", rel);
            }
            Action::DeleteRemote => {
                let source = match r {
                    Some(entry) => entry,
                    None => continue,
                };
                if !source.is_dir {
                    let data = client.download(rel).await?;
                    let backed = backup_bytes(&data, &backup_root, rel)?;
                    add_conflict(task, state, app, rel, "localDeleted", backed);
                }
                client.delete(rel, source.is_dir).await?;
                log_change(task, state, app, "warn", "本地已删除，远端文件已移除（有备份）", rel);
            }
        }

        if !baseline_set && !matches!(action, Action::DeleteLocal | Action::DeleteRemote) {
            insert_baseline(&mut next, rel, l, r);
        }
    }

    let mut baseline = state.baseline.lock().unwrap();
    baseline.tasks.insert(task.id.clone(), next);
    let snapshot = baseline.clone();
    drop(baseline);
    state.store.save_baseline(&snapshot)?;

    Ok(changes_count)
}

fn insert_baseline(
    next: &mut TaskBaseline,
    rel: &str,
    local: Option<&LocalEntry>,
    remote: Option<&DavEntry>,
) {
    let value = if let Some(l) = local {
        BaselineFile {
            size: l.size,
            local_mtime: l.modified,
            remote_mtime: remote.and_then(|r| r.modified).unwrap_or(l.modified),
            is_dir: l.is_dir,
        }
    } else if let Some(r) = remote {
        BaselineFile {
            size: r.size,
            local_mtime: r.modified.unwrap_or(0),
            remote_mtime: r.modified.unwrap_or(0),
            is_dir: r.is_dir,
        }
    } else {
        return;
    };
    next.files.insert(rel.to_string(), value);
}

fn log_change(
    task: &SyncTask,
    state: &Arc<AppState>,
    app: &AppHandle,
    level: &str,
    message: &str,
    rel: &str,
) {
    state.log(
        app,
        LogEntry::new(
            Some(&task.id),
            &task.name,
            level,
            message,
            Some(rel.to_string()),
        ),
    );
}

fn add_conflict(
    task: &SyncTask,
    state: &Arc<AppState>,
    app: &AppHandle,
    rel: &str,
    action: &str,
    backup_path: PathBuf,
) {
    state.add_conflict(ConflictRecord {
        id: uuid::Uuid::new_v4().to_string(),
        task_id: task.id.clone(),
        task_name: task.name.clone(),
        path: rel.to_string(),
        action: action.to_string(),
        backup_path: backup_path.to_string_lossy().into_owned(),
        timestamp: Utc::now().timestamp_millis(),
    });
    let _ = app;
}

/// 供命令层调用：检查 WebDAV 连接；本地路径已填写时一并校验存在性。
pub async fn test_connection(task: &SyncTask) -> Result<usize> {
    if !task.local_path.trim().is_empty() {
        let path = Path::new(task.local_path.trim());
        if !path.is_dir() {
            bail!("本地文件夹不存在或不是目录：{}", task.local_path);
        }
    }
    let client = new_client(task)?;
    client.check().await
}
