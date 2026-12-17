mod commands;
mod engine;
mod models;
mod state;
mod store;
mod webdav;

use std::sync::Arc;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use crate::state::AppState;

/// 把 panic 写入日志文件：从 Finder / launchd 启动时没有终端，崩溃信息会丢失。
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = format!(
            "[{}] {}\n{:?}\n\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            info,
            std::backtrace::Backtrace::force_capture()
        );
        if let Some(base) = dirs::data_dir() {
            let dir = base.join("FreeSync");
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("panic.log"))
            {
                use std::io::Write;
                let _ = file.write_all(message.as_bytes());
            }
        }
        eprintln!("{message}");
        default_hook(info);
    }));
}

/// 后台常驻时隐藏 Dock 图标：窗口收进托盘后只保留菜单栏图标。
#[cfg(target_os = "macos")]
fn set_dock_visible(app: &tauri::AppHandle, visible: bool) {
    let policy = if visible {
        tauri::ActivationPolicy::Regular
    } else {
        tauri::ActivationPolicy::Accessory
    };
    let _ = app.set_activation_policy(policy);
}

#[cfg(not(target_os = "macos"))]
fn set_dock_visible(_app: &tauri::AppHandle, _visible: bool) {}

pub fn run() {
    install_panic_hook();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let shared = Arc::new(AppState::new());
            shared.initialize();
            state::init_app_handle(app.handle());
            app.manage(shared.clone());

            // 系统托盘：macOS 上重点保证常驻与快速同步。
            let show_item = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
            let sync_item =
                MenuItem::with_id(app, "sync_all", "立即同步全部任务", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出 FreeSync", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &sync_item, &quit_item])?;

            let tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        set_dock_visible(app, true);
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "sync_all" => {
                        let state = app.state::<Arc<AppState>>();
                        let tasks: Vec<models::SyncTask> = state
                            .config()
                            .tasks
                            .into_iter()
                            .filter(|task| task.enabled)
                            .collect();
                        let shared = (*state).clone();
                        let handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            for task in tasks {
                                let _ = engine::run_once(&task, &shared, &handle).await;
                            }
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                });

            // macOS 菜单栏里所有 App 都用单色模板图标：透明底 + 白色图形，
            // 系统会自动按浅色/深色模式反色，不会像以前那样显示一块蓝色方底。
            #[cfg(target_os = "macos")]
            let tray_builder =
                tray_builder.icon_templated(tauri::include_image!("icons/tray.png"));
            #[cfg(not(target_os = "macos"))]
            let tray_builder = tray_builder.icon(app.default_window_icon().cloned().unwrap());

            let _tray = tray_builder.build(app)?;

            // 关闭窗口默认收进托盘，避免误关闭导致同步中断。
            if let Some(window) = app.get_webview_window("main") {
                let close_state = shared.clone();
                let window_for_hide = window.clone();
                let app_for_hide = app.handle().clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        if close_state.config().settings.close_to_tray {
                            api.prevent_close();
                            let _ = window_for_hide.hide();
                            // 收进托盘后不再占用 Dock 与 Cmd+Tab 列表。
                            set_dock_visible(&app_for_hide, false);
                        }
                    }
                });
            }

            let handle = app.handle().clone();
            engine::start_all(&handle, &shared);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_tasks,
            commands::get_settings,
            commands::save_settings,
            commands::get_statuses,
            commands::get_logs,
            commands::clear_logs,
            commands::get_conflicts,
            commands::delete_conflict,
            commands::get_backup_stats,
            commands::cleanup_backups,
            commands::test_connection,
            commands::save_task,
            commands::delete_task,
            commands::set_task_enabled,
            commands::sync_now,
            commands::sync_all,
            commands::reveal_path,
            commands::app_info,
            commands::get_autostart,
            commands::set_autostart,
        ])
        .build(tauri::generate_context!())
        .expect("FreeSync 启动失败")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            {
                // 后台无 Dock 图标时，重新双击 App 也应把窗口唤回来。
                if let tauri::RunEvent::Reopen { .. } = event {
                    set_dock_visible(app, true);
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = (app, event);
            }
        });
}
