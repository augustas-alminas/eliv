#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod daemon;
mod file_drop;
mod ui_token;
mod updater;
mod user_path;

use clap::Parser;
use daemon::{DaemonConfig, ManagedDaemon, is_allowed_in_app_url};
use eliv_core::config::ElivConfig;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::NewWindowResponse;
use tauri::window::Color;
use tauri::{AppHandle, Manager, RunEvent, Theme, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

const MAIN_WINDOW_LABEL: &str = "main";
const TRAY_ID: &str = "eliv-tray";
const MENU_OPEN: &str = "open";
const MENU_BROWSER: &str = "browser";
const MENU_UPDATES: &str = "updates";
const MENU_QUIT: &str = "quit";

#[derive(Debug, Parser)]
#[command(name = "eliv-desktop", version, about = "ELIV desktop shell")]
struct DesktopCli {
    /// Override path to config.toml
    #[arg(long, env = "ELIV_CONFIG")]
    config: Option<PathBuf>,

    /// Override path to data directory (SQLite, run logs)
    #[arg(long, env = "ELIV_DATA_DIR")]
    data_dir: Option<PathBuf>,

    /// Override server host
    #[arg(long)]
    host: Option<String>,

    /// Override server port
    #[arg(long)]
    port: Option<u16>,

    /// Serve a specific built frontend directory
    #[arg(long)]
    ui_dir: Option<PathBuf>,

    /// Internal installer hook: add or remove a directory from HKCU\Environment\Path
    #[arg(long, hide = true, value_enum)]
    update_user_path: Option<user_path::UserPathAction>,

    /// Directory for --update-user-path (defaults to ELIV_INSTDIR)
    #[arg(long, hide = true, env = "ELIV_INSTDIR")]
    user_path_dir: Option<PathBuf>,
}

pub(crate) struct DesktopState {
    pub(crate) daemon: Mutex<ManagedDaemon>,
    pub(crate) daemon_origin: String,
    pub(crate) quitting: Arc<AtomicBool>,
    pub(crate) updater: Mutex<updater::UpdaterState>,
    pub(crate) updates_menu_item: Mutex<Option<MenuItem<tauri::Wry>>>,
}

fn show_and_focus_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub(crate) fn ensure_daemon_and_navigate(app: AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<DesktopState>();
        let (result, base_url, log_tail) = {
            let mut guard = state.daemon.lock().expect("daemon mutex poisoned");
            let res = guard.ensure_running();
            let url = guard.config.base_url.clone();
            let tail = if res.is_err() {
                guard.read_log_tail(24)
            } else {
                String::new()
            };
            (res, url, tail)
        };

        let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
            return;
        };

        match result {
            Ok(_) => {
                if let Ok(parsed) = Url::parse(&base_url) {
                    let _ = win.navigate(parsed);
                }
            }
            Err(err) => {
                let title_json = serde_json::to_string("Could not start ELIV daemon")
                    .unwrap_or_else(|_| "\"Error\"".to_string());
                let msg_json =
                    serde_json::to_string(&err.to_string()).unwrap_or_else(|_| "\"Unknown error\"".to_string());
                let log_json =
                    serde_json::to_string(&log_tail).unwrap_or_else(|_| "\"\"".to_string());
                let script = format!(
                    "window.__elivSetBootState && window.__elivSetBootState({title_json}, {msg_json}, true, {log_json});"
                );
                let _ = win.eval(&script);
            }
        }
    });
}

fn open_external(app: &AppHandle, url: &str) {
    let _ = app.opener().open_url(url, None::<&str>);
}

#[cfg(windows)]
fn ensure_windows_aumid_registered(data_dir: &std::path::Path, app_id: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let _ = std::fs::create_dir_all(data_dir);
    let icon_path = data_dir.join("eliv-notification-icon.png");
    let icon_bytes = include_bytes!("../icons/128x128.png");
    let needs_icon = std::fs::metadata(&icon_path)
        .map(|m| m.len() != icon_bytes.len() as u64)
        .unwrap_or(true);
    if needs_icon {
        let _ = std::fs::write(&icon_path, icon_bytes);
    }

    let key = format!(r"HKCU\Software\Classes\AppUserModelId\{app_id}");
    let icon_str = icon_path.to_string_lossy().into_owned();
    for (name, value) in [
        ("DisplayName", "ELIV"),
        ("IconUri", icon_str.as_str()),
        ("IconBackgroundColor", "0"),
    ] {
        let _ = std::process::Command::new("reg")
            .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
}

#[cfg(not(windows))]
fn ensure_windows_aumid_registered(_data_dir: &std::path::Path, _app_id: &str) {}

fn quit_cleanly(app: &AppHandle) {
    let state = app.state::<DesktopState>();
    state.quitting.store(true, Ordering::SeqCst);
    {
        let mut guard = state.daemon.lock().expect("daemon mutex poisoned");
        guard.shutdown_if_owned();
    }
    app.exit(0);
}

fn main() {
    let cli = DesktopCli::parse();
    if let Some(action) = cli.update_user_path {
        let Some(dir) = cli.user_path_dir else {
            std::process::exit(2);
        };
        if let Err(err) = user_path::apply(action, &dir) {
            eprintln!("eliv-desktop: failed to update user PATH: {err}");
            std::process::exit(1);
        }
        return;
    }

    let config_path = cli
        .config
        .unwrap_or_else(ElivConfig::default_config_path);
    let data_dir = cli.data_dir.unwrap_or_else(ElivConfig::default_data_dir);
    let cfg = ElivConfig::load_or_create(&config_path).unwrap_or_default();

    let bind_host = cli.host.unwrap_or(cfg.server.host);
    let port = cli.port.unwrap_or(cfg.server.port);
    let notif_data_dir = data_dir.clone();
    let daemon_cfg = DaemonConfig::new(config_path, data_dir, bind_host, port, cli.ui_dir);
    let connect_host = daemon_cfg.connect_host.clone();
    let base_url = daemon_cfg.base_url.clone();
    let daemon_origin = base_url.trim_end_matches('/').to_string();

    let quitting = Arc::new(AtomicBool::new(false));
    let desktop_state = DesktopState {
        daemon: Mutex::new(ManagedDaemon::new(daemon_cfg)),
        daemon_origin: daemon_origin.clone(),
        quitting: Arc::clone(&quitting),
        updater: Mutex::new(updater::UpdaterState::default()),
        updates_menu_item: Mutex::new(None),
    };

    let app = tauri::Builder::default()
        .manage(desktop_state)
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_and_focus_main(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            updater::check_update,
            updater::download_update,
            updater::apply_update,
            ui_token::get_ui_token
        ])
        .setup(move |app| {
            app.add_capability(updater::updater_capability(&daemon_origin, MAIN_WINDOW_LABEL))?;
            app.add_capability(ui_token::ui_token_capability(&daemon_origin, MAIN_WINDOW_LABEL))?;
            ensure_windows_aumid_registered(&notif_data_dir, &app.config().identifier);
            let focus_handle = app.handle().clone();
            let _ = app.notification().on_action(move |_performed| {
                show_and_focus_main(&focus_handle);
            });
            let open_item = MenuItem::with_id(app, MENU_OPEN, "Open ELIV", true, None::<&str>)?;
            let browser_item =
                MenuItem::with_id(app, MENU_BROWSER, "Open in Browser", true, None::<&str>)?;
            let updates_item =
                MenuItem::with_id(app, MENU_UPDATES, "Check for Updates…", true, None::<&str>)?;
            if let Ok(mut slot) = app.state::<DesktopState>().updates_menu_item.lock() {
                *slot = Some(updates_item.clone());
            }
            let sep = PredefinedMenuItem::separator(app)?;
            let quit_item = MenuItem::with_id(app, MENU_QUIT, "Quit ELIV", true, None::<&str>)?;
            let tray_menu = Menu::with_items(
                app,
                &[&open_item, &browser_item, &updates_item, &sep, &quit_item],
            )?;

            let tray_icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;
            let browser_url = base_url.clone();

            TrayIconBuilder::with_id(TRAY_ID)
                .icon(tray_icon)
                .tooltip("ELIV")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    MENU_OPEN => {
                        show_and_focus_main(app);
                        let healthy = {
                            let state = app.state::<DesktopState>();
                            let guard = state.daemon.lock().expect("daemon mutex poisoned");
                            guard.is_healthy()
                        };
                        if !healthy {
                            ensure_daemon_and_navigate(app.clone());
                        }
                    }
                    MENU_BROWSER => open_external(app, &browser_url),
                    MENU_UPDATES => {
                        show_and_focus_main(app);
                        if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                            let _ = win.eval("window.dispatchEvent(new CustomEvent('eliv:check-updates'));");
                        }
                    }
                    MENU_QUIT => quit_cleanly(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_and_focus_main(tray.app_handle());
                    }
                })
                .build(app)?;

            let nav_handle = app.handle().clone();
            let nav_host = connect_host.clone();
            let popup_handle = app.handle().clone();
            let popup_host = connect_host.clone();

            let window = WebviewWindowBuilder::new(
                app,
                MAIN_WINDOW_LABEL,
                WebviewUrl::App("index.html".into()),
            )
            .title("ELIV")
            .decorations(false)
            .shadow(true)
            .inner_size(1360.0, 880.0)
            .min_inner_size(380.0, 480.0)
            .center()
            .theme(Some(Theme::Dark))
            .background_color(Color(16, 15, 18, 255))
            .on_navigation(move |url| {
                let raw = url.as_str();
                if is_allowed_in_app_url(raw, &nav_host, port) {
                    true
                } else {
                    if raw.starts_with("http://") || raw.starts_with("https://") {
                        open_external(&nav_handle, raw);
                    }
                    false
                }
            })
            .on_new_window(move |url, _features| {
                let raw = url.as_str();
                if !is_allowed_in_app_url(raw, &popup_host, port)
                    && (raw.starts_with("http://") || raw.starts_with("https://"))
                {
                    open_external(&popup_handle, raw);
                }
                NewWindowResponse::Deny
            })
            .build()?;

            let close_win = window.clone();
            let close_quitting = Arc::clone(&quitting);
            let drop_origin = daemon_origin.clone();
            let drop_tracker = Mutex::new(file_drop::DragDropTracker::default());
            window.on_window_event(move |event| match event {
                WindowEvent::CloseRequested { api, .. }
                    if !close_quitting.load(Ordering::SeqCst) =>
                {
                    api.prevent_close();
                    let _ = close_win.hide();
                }
                WindowEvent::DragDrop(drop_event) => {
                    if let Ok(mut tracker) = drop_tracker.lock() {
                        file_drop::handle_drag_drop(&close_win, &drop_origin, drop_event, &mut tracker);
                    }
                }
                _ => {}
            });

            ensure_daemon_and_navigate(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error building ELIV desktop application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            let state = app_handle.state::<DesktopState>();
            let mut guard = state.daemon.lock().expect("daemon mutex poisoned");
            guard.shutdown_if_owned();
        }
    });
}
