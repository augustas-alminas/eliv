pub mod compaction;
pub mod companions;
pub mod delegation;
pub mod drafts;
pub mod embedded_ui;
pub mod git_probes;
pub mod preferences;
pub mod preview;
pub mod profile_versions;
pub mod profiles;
pub mod projects;
pub mod pulls;
pub mod routes;
pub mod search;
pub mod secrets;
pub mod state;
pub mod titles;
pub mod watcher;
pub mod workflow_packs;
pub mod workflow_runner;
pub mod workflow_triggers;
pub mod workflows;

use anyhow::Result;
use axum::Router;
use eliv_core::config::ElivConfig;
use eliv_core::db::Db;
use eliv_pty::PtyManager;
use state::AppState;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tracing::info;

pub struct ServeOptions {
    pub config: ElivConfig,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub host_override: Option<String>,
    pub port_override: Option<u16>,
    pub ui_dir: Option<PathBuf>,
}

pub fn create_state(
    config: ElivConfig,
    config_path: PathBuf,
    data_dir: PathBuf,
    bind_url: String,
) -> Result<Arc<AppState>> {
    std::fs::create_dir_all(&data_dir)?;
    let db = Db::open(&ElivConfig::db_path(&data_dir))?;
    db.reconcile_on_startup()?;
    workflow_triggers::seed_builtin_templates(&db);

    let eliv_exe = std::env::current_exe().ok();
    if let Some(ref exe) = eliv_exe {
        eliv_providers::prepare_all_ephemeral(&data_dir, exe);
    }

    let pty = PtyManager::new(config.terminal.scrollback_bytes);
    Ok(Arc::new(AppState::new(
        config,
        config_path,
        data_dir,
        eliv_exe,
        db,
        pty,
        bind_url,
    )))
}

pub fn build_router(state: Arc<AppState>, ui_dir: Option<PathBuf>) -> Router {
    routes::router(state, ui_dir)
}

pub async fn serve(options: ServeOptions) -> Result<()> {
    let host = options
        .host_override
        .unwrap_or_else(|| options.config.server.host.clone());
    let port = options.port_override.unwrap_or(options.config.server.port);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let listener = TcpListener::bind(addr).await?;
    let local_addr = listener.local_addr()?;
    let eliv_url = format!("http://{local_addr}");

    let state = create_state(
        options.config,
        options.config_path,
        options.data_dir,
        eliv_url.clone(),
    )?;
    state.detect_project_layouts().await;
    pulls::spawn_startup_refresh(&state);
    compaction::spawn_sweep(&state);
    titles::spawn_startup_sweep(&state);
    search::spawn_indexer(&state);
    let ui_dir = options.ui_dir.or_else(discover_ui_dir);
    state.delegations.spawn_idle_child_sweeper(&state);
    state.workflows.spawn_worktree_orphan_sweep(&state);
    state.workflows.spawn_managed_resume_on_boot(&state);
    workflow_triggers::spawn_trigger_loop(&state);
    let app = build_router(Arc::clone(&state), ui_dir.clone());

    info!(
        url = %eliv_url,
        ui = ?ui_dir,
        embedded_ui = embedded_ui::is_available(),
        "eliv server listening"
    );
    if !state.ui_token_from_env {
        eprintln!(
            "ELIV UI capability URL (standalone browser mode): {eliv_url}/#ui_token={}",
            state.ui_token
        );
    }

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(Arc::clone(&state.shutdown_notify)))
        .await?;

    info!("shutting down active PTYs");
    state.pty.kill_all();
    Ok(())
}

fn discover_ui_dir() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("web/apps/eliv-web/dist"),
        PathBuf::from("apps/eliv-web/dist"),
    ];
    candidates
        .into_iter()
        .find(|dir| dir.join("index.html").is_file())
}

async fn shutdown_signal(notify: Arc<tokio::sync::Notify>) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
        _ = notify.notified() => {},
    }
}
