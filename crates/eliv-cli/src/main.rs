mod delegation;
mod workflow;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use eliv_core::config::{ElivConfig, expand_tilde, normalize_path, slugify_id};
use eliv_core::db::Db;
use eliv_server::ServeOptions;
use std::path::PathBuf;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "eliv",
    version,
    about = "ELIV — Execution Layer & Interactive View (local-first multi-agent host)"
)]
struct Cli {
    /// Override path to config.toml
    #[arg(long, global = true, env = "ELIV_CONFIG")]
    config: Option<PathBuf>,

    /// Override path to data directory (SQLite, run logs)
    #[arg(long, global = true, env = "ELIV_DATA_DIR")]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the local daemon and serve the web UI
    Serve {
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        port: Option<u16>,
        /// Serve a specific built frontend directory
        #[arg(long)]
        ui_dir: Option<PathBuf>,
    },
    /// List configured harness profiles and availability
    Profiles,
    /// Manage registered project roots
    Projects {
        #[command(subcommand)]
        action: ProjectAction,
    },
    /// Inspect or manage persisted sessions
    Sessions {
        #[command(subcommand)]
        action: SessionAction,
    },
    /// Inspect or manage per-project lifecycle hooks (never modifies global configs)
    Hooks {
        #[command(subcommand)]
        action: HookAction,
    },
    /// Verify config, binaries, profile isolation, hooks, and data paths
    Doctor,
    /// Open a file (optionally at `:line`) in the preview panel
    Open {
        target: String,
        #[arg(long)]
        session: Option<String>,
    },
    /// Set a session's title (defaults to $ELIV_SESSION_ID; respects user renames unless --force)
    Title {
        title: String,
        #[arg(long)]
        session: Option<String>,
        /// Override even a manually renamed session title (pins as user-set)
        #[arg(long)]
        force: bool,
    },
    /// Delegate a task to another interactive harness profile
    Delegate {
        #[arg(long)]
        to: String,
        #[arg(long)]
        wait: bool,
        #[arg(long)]
        timeout: Option<String>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        parent: Option<String>,
        /// Prompt text, or `-` to read from stdin
        prompt: String,
    },
    /// Wait for, message, list, or cancel delegated runs
    Runs {
        #[command(subcommand)]
        action: RunsAction,
    },
    /// Inspect workflows or invoke explicitly agent-callable workflow bindings
    Workflow {
        #[command(subcommand)]
        action: WorkflowAction,
    },
    /// Fast internal hook bridge invoked by harness lifecycle hooks
    Hook {
        harness: String,
        event: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum RunsAction {
    /// Wait for one or more delegated runs to finish and print their replies
    Wait {
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long)]
        timeout: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Send a follow-up message to one or more delegated runs (or --all children)
    Send {
        /// Target run IDs followed by the message as the final argument (or pass --all <message>)
        #[arg(required = true)]
        args: Vec<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        wait: bool,
        #[arg(long)]
        timeout: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List delegated runs (default: children of $ELIV_SESSION_ID)
    List {
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// Cancel one or more active delegated runs
    Cancel {
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum WorkflowAction {
    /// List configured workflow bindings (read-only)
    List {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Show status, steps, and pending approvals for a workflow run
    Status {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Invoke an explicitly agent-callable workflow binding (by ID or name)
    Run {
        target: String,
        /// Optional JSON object or plain-text notes (pass `-` to read from stdin)
        #[arg(long)]
        input: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        wait: bool,
        #[arg(long)]
        timeout: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ProjectAction {
    List,
    Add {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        default_profile: Option<String>,
    },
    Remove {
        id: String,
    },
}

#[derive(Debug, Subcommand)]
enum HookAction {
    /// Show provider hook readiness for every registered project
    Status,
    /// Enable project-local hooks for a registered project (e.g. `.agents/hooks.json` for agy)
    Enable {
        #[arg(long)]
        project: String,
        #[arg(long, default_value = "agy")]
        harness: String,
    },
    /// Remove ELIV's project-local hook entry from a registered project
    Remove {
        #[arg(long)]
        project: String,
        #[arg(long, default_value = "agy")]
        harness: String,
    },
}

#[derive(Debug, Subcommand)]
enum SessionAction {
    List {
        #[arg(long)]
        all: bool,
    },
    Settle {
        id: String,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Handle `eliv hook` synchronously without spinning up the Tokio runtime for minimal latency.
    if let Commands::Hook { harness, event } = cli.command {
        let code = delegation::run_hook_sync(&harness, event.as_deref());
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }

    tracing_subscriber::fmt()
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let rt = tokio::runtime::Runtime::new()?;
    let code = rt.block_on(run_async(cli))?;
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

async fn run_async(cli: Cli) -> Result<i32> {
    let config_path = cli
        .config
        .unwrap_or_else(ElivConfig::default_config_path);
    let data_dir = cli.data_dir.unwrap_or_else(ElivConfig::default_data_dir);

    match cli.command {
        Commands::Serve { host, port, ui_dir } => {
            let config = ElivConfig::load_or_create(&config_path)?;
            eliv_server::serve(ServeOptions {
                config,
                config_path,
                data_dir,
                host_override: host,
                port_override: port,
                ui_dir,
            })
            .await?;
        }
        Commands::Profiles => {
            let db_profiles = Db::open(&ElivConfig::db_path(&data_dir))
                .and_then(|db| db.list_profiles())
                .unwrap_or_default();
            let profiles = eliv_core::profiles::profiles_map(&db_profiles);
            let public = eliv_core::profiles::public_profiles_from(&profiles);
            let versions = probe_cli_profile_versions(&profiles).await;
            if public.is_empty() {
                println!("No profiles configured yet. Add one in Settings → Profiles.");
            }
            for p in public {
                let state = if p.available { "ready" } else { "missing" };
                let del = if p.allow_delegation {
                    "delegate=on"
                } else if p.supports_delegation {
                    "delegate=opt-in"
                } else {
                    "delegate=off"
                };
                let ver = versions
                    .get(&p.name)
                    .map(|v| format!("v{v}"))
                    .unwrap_or_else(|| "-".to_string());
                println!(
                    "{:<14} {:<8} {:<8} {:<16} {:<10} binary={}",
                    p.name,
                    p.harness.as_str(),
                    state,
                    del,
                    ver,
                    p.binary
                );
            }
        }
        Commands::Projects { action } => {
            let db = Db::open(&ElivConfig::db_path(&data_dir))?;
            match action {
                ProjectAction::List => {
                    for proj in db.list_projects(false)? {
                        println!("{:<18} {:<20} {}", proj.id, proj.name, proj.root_path);
                    }
                }
                ProjectAction::Add {
                    path,
                    name,
                    default_profile,
                } => {
                    let expanded = PathBuf::from(expand_tilde(&path.to_string_lossy()));
                    if !expanded.is_dir() {
                        bail!("Directory does not exist: {}", expanded.display());
                    }
                    let root_path = normalize_path(&expanded);
                    let display = name.unwrap_or_else(|| {
                        expanded
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "project".to_string())
                    });
                    let id = slugify_id(&display);
                    let proj =
                        db.upsert_project(&id, &display, &root_path, default_profile.as_deref())?;
                    println!("Registered project {} ({})", proj.id, proj.root_path);
                }
                ProjectAction::Remove { id } => {
                    if db.archive_project(&id)? {
                        println!("Archived project {id}");
                    } else {
                        bail!("Project not found: {id}");
                    }
                }
            }
        }
        Commands::Sessions { action } => {
            let db = Db::open(&ElivConfig::db_path(&data_dir))?;
            match action {
                SessionAction::List { all } => {
                    for s in db.list_sessions(None)? {
                        if !all && s.status == eliv_core::SessionStatus::Settled {
                            continue;
                        }
                        println!(
                            "{}  {:<10} {:<10} {:<16} {}",
                            s.id,
                            s.status.as_str(),
                            s.profile_name,
                            s.project_id,
                            s.title
                        );
                    }
                }
                SessionAction::Settle { id } => {
                    if db.set_session_settled(&id, true)?.is_some() {
                        println!("Settled session {id}");
                    } else {
                        bail!("Session not found: {id}");
                    }
                }
            }
        }
        Commands::Hooks { action } => {
            let db = Db::open(&ElivConfig::db_path(&data_dir))?;
            let exe = std::env::current_exe()?;
            eliv_providers::prepare_all_ephemeral(&data_dir, &exe);
            match action {
                HookAction::Status => {
                    for proj in db.list_projects(false)? {
                        println!("Project {} ({})", proj.name, proj.root_path);
                        for st in eliv_providers::inspect_project_all(
                            std::path::Path::new(&proj.root_path),
                            &data_dir,
                            Some(&exe),
                        ) {
                            let label = if st.ready {
                                "READY"
                            } else if st.stale {
                                "STALE"
                            } else {
                                "OFF"
                            };
                            println!("  {:<8} {:<7} {}", st.harness.as_str(), label, st.detail);
                        }
                    }
                }
                HookAction::Enable { project, harness } => {
                    let kind = eliv_core::HarnessKind::parse(&harness)
                        .ok_or_else(|| anyhow::anyhow!("Unknown harness: {harness}"))?;
                    let proj = db
                        .get_project(&project)?
                        .ok_or_else(|| anyhow::anyhow!("Project not found: {project}"))?;
                    let st = eliv_providers::provider_for(kind).install_project_hooks(
                        std::path::Path::new(&proj.root_path),
                        &data_dir,
                        &exe,
                    )?;
                    println!(
                        "Enabled {} hooks for {}: {}",
                        kind.as_str(),
                        proj.name,
                        st.path.unwrap_or_else(|| st.detail.clone())
                    );
                }
                HookAction::Remove { project, harness } => {
                    let kind = eliv_core::HarnessKind::parse(&harness)
                        .ok_or_else(|| anyhow::anyhow!("Unknown harness: {harness}"))?;
                    let proj = db
                        .get_project(&project)?
                        .ok_or_else(|| anyhow::anyhow!("Project not found: {project}"))?;
                    let _ = eliv_providers::provider_for(kind).uninstall_project_hooks(
                        std::path::Path::new(&proj.root_path),
                        &data_dir,
                        Some(&exe),
                    )?;
                    println!("Removed {} hooks from {}", kind.as_str(), proj.name);
                }
            }
        }
        Commands::Doctor => {
            let exists = config_path.exists();
            let _ = ElivConfig::load_or_create(&config_path)?;
            let exe = std::env::current_exe().ok();
            println!(
                "Config:   {} ({})",
                config_path.display(),
                if exists { "existing" } else { "created" }
            );
            println!("Data dir: {}", data_dir.display());
            println!("DB path:  {}", ElivConfig::db_path(&data_dir).display());
            println!("GitHub:   {}", eliv_core::github::gh_status().describe());
            println!("\nProfiles:");
            let db_profiles = Db::open(&ElivConfig::db_path(&data_dir))
                .and_then(|db| db.list_profiles())
                .unwrap_or_default();
            let profiles = eliv_core::profiles::profiles_map(&db_profiles);
            let public = eliv_core::profiles::public_profiles_from(&profiles);
            let versions = probe_cli_profile_versions(&profiles).await;
            if public.is_empty() {
                println!("  (none configured — add profiles in Settings → Profiles)");
            }
            for p in public {
                let state = if p.available { "OK" } else { "NOT FOUND" };
                let mode = match p.hook_mode {
                    eliv_core::HookMode::None => "none",
                    eliv_core::HookMode::EphemeralCli => "ephemeral",
                    eliv_core::HookMode::ProjectLocal => "per-project",
                };
                let cfg_dir = p
                    .config_dir
                    .as_deref()
                    .and_then(|v| {
                        let key = eliv_core::profiles::config_dir_env_key(p.harness)?;
                        let expanded = expand_tilde(v);
                        let suffix = if std::path::Path::new(&expanded).is_dir() {
                            ""
                        } else {
                            " (new — initialize on first launch)"
                        };
                        Some(format!(" {key}={expanded}{suffix}"))
                    })
                    .unwrap_or_default();
                let del = if p.allow_delegation {
                    "on"
                } else if p.supports_delegation {
                    "opt-in"
                } else {
                    "off"
                };
                let ver = versions
                    .get(&p.name)
                    .map(|v| format!("v{v}"))
                    .unwrap_or_else(|| "-".to_string());
                println!(
                    "  {:<12} [{:<6}] {:<9} {:<10} hooks={:<11} delegate={:<6} ({}){}",
                    p.name,
                    p.harness.as_str(),
                    state,
                    ver,
                    mode,
                    del,
                    p.binary,
                    cfg_dir
                );
            }
            for (harness, dir, names) in eliv_core::profiles::config_dir_collisions_for(&profiles) {
                let key = eliv_core::profiles::config_dir_env_key(harness).unwrap_or("config_dir");
                println!(
                    "  NOTE: {} profiles {} share {key}={} (fine for flag/model presets; set distinct directories to keep config and transcripts separate)",
                    harness.as_str(),
                    names.join(", "),
                    dir
                );
            }
            if let Ok(db) = Db::open(&ElivConfig::db_path(&data_dir))
                && let Ok(projects) = db.list_projects(false)
                && !projects.is_empty()
            {
                println!("\nProjects (project-local hooks):");
                for proj in projects {
                    let agy = eliv_providers::provider_for(eliv_core::HarnessKind::Agy)
                        .inspect_project_hooks(
                            std::path::Path::new(&proj.root_path),
                            &data_dir,
                            exe.as_deref(),
                        );
                    let agy_state = if agy.ready {
                        "READY"
                    } else if agy.stale {
                        "STALE"
                    } else {
                        "OPT-IN"
                    };
                    println!("  {:<16} agy={:<6} ({})", proj.name, agy_state, proj.root_path);
                }
            }
        }
        Commands::Open { target, session } => {
            let config = ElivConfig::load_or_create(&config_path)?;
            run_open_command(&config, &target, session.as_deref())?;
        }
        Commands::Title {
            title,
            session,
            force,
        } => {
            let config = ElivConfig::load_or_create(&config_path)?;
            run_title_command(&config, &title, session.as_deref(), force)?;
        }
        Commands::Delegate {
            to,
            wait,
            timeout,
            json,
            title,
            model,
            effort,
            cwd,
            parent,
            prompt,
        } => {
            let config = ElivConfig::load_or_create(&config_path)?;
            return delegation::run_delegate_cmd(
                &config,
                delegation::DelegateCmdArgs {
                    to,
                    wait,
                    timeout,
                    json,
                    title,
                    model,
                    effort,
                    cwd,
                    parent,
                    prompt,
                },
            );
        }
        Commands::Runs { action } => {
            let config = ElivConfig::load_or_create(&config_path)?;
            return match action {
                RunsAction::Wait { ids, timeout, json } => {
                    delegation::run_wait_cmd(&config, &ids, timeout.as_deref(), json)
                }
                RunsAction::Send {
                    args,
                    all,
                    wait,
                    timeout,
                    json,
                } => {
                    if all {
                        if args.len() != 1 {
                            bail!("With --all, pass exactly one argument: the message (or '-')");
                        }
                        delegation::run_send_cmd(
                            &config,
                            &[],
                            true,
                            wait,
                            timeout.as_deref(),
                            json,
                            &args[0],
                        )
                    } else {
                        if args.len() < 2 {
                            bail!("Usage: eliv runs send <id>... <message | -> (or --all <message | ->)");
                        }
                        let (ids, msg_slice) = args.split_at(args.len() - 1);
                        delegation::run_send_cmd(
                            &config,
                            ids,
                            false,
                            wait,
                            timeout.as_deref(),
                            json,
                            &msg_slice[0],
                        )
                    }
                }
                RunsAction::List { all, json } => delegation::run_list_cmd(&config, all, json),
                RunsAction::Cancel { ids, json } => delegation::run_cancel_cmd(&config, &ids, json),
            };
        }
        Commands::Workflow { action } => {
            let config = ElivConfig::load_or_create(&config_path)?;
            return match action {
                WorkflowAction::List { project, json } => {
                    workflow::run_workflow_list(&config, project.as_deref(), json)
                }
                WorkflowAction::Status { run_id, json } => {
                    workflow::run_workflow_status(&config, &run_id, json)
                }
                WorkflowAction::Run {
                    target,
                    input,
                    dry_run,
                    wait,
                    timeout,
                    json,
                } => workflow::run_workflow_invoke(
                    &config,
                    workflow::RunWorkflowArgs {
                        target,
                        input,
                        dry_run,
                        wait,
                        timeout,
                        json,
                    },
                ),
            };
        }
        Commands::Hook { .. } => unreachable!(),
    }

    Ok(0)
}

fn run_open_command(config: &ElivConfig, target: &str, session_override: Option<&str>) -> Result<()> {
    let (raw_path, line) = eliv_server::preview::parse_target_with_line(target);
    let expanded = PathBuf::from(expand_tilde(raw_path));
    let abs = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir()?.join(expanded)
    };
    if !abs.is_file() {
        bail!("File not found: {}", abs.display());
    }
    let normalized = normalize_path(&abs);

    let eliv_url = delegation::resolve_eliv_url(config);

    let session_id = session_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("ELIV_SESSION_ID")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });

    let body = serde_json::json!({
        "path": normalized,
        "line": line,
        "session_id": session_id,
        "source": "cli_open",
    })
    .to_string();

    let (status, resp_body) = delegation::http_request(
        &eliv_url,
        "POST",
        "/api/preview/open",
        Some(&body),
        Duration::from_secs(3),
    )?;
    if !(200..300).contains(&status) {
        let msg = serde_json::from_str::<serde_json::Value>(&resp_body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
            .unwrap_or_else(|| format!("Server returned HTTP {status}"));
        bail!("{msg}");
    }

    match line {
        Some(l) => println!("Opened {normalized}:{l}"),
        None => println!("Opened {normalized}"),
    }
    Ok(())
}

fn run_title_command(
    config: &ElivConfig,
    raw_title: &str,
    session_override: Option<&str>,
    force: bool,
) -> Result<()> {
    let Some(clean) = eliv_core::titles::clean_manual_title(raw_title) else {
        bail!("Session title cannot be empty");
    };
    let session_id = session_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("ELIV_SESSION_ID")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .ok_or_else(|| anyhow::anyhow!("No session ID: pass --session <id> or run inside ELIV"))?;

    let eliv_url = delegation::resolve_eliv_url(config);
    let body = serde_json::json!({
        "title": clean,
        "title_source": if force { "user" } else { "agent" },
    })
    .to_string();

    let path = format!("/api/sessions/{session_id}");
    let (status, resp_body) =
        delegation::http_request(&eliv_url, "PATCH", &path, Some(&body), Duration::from_secs(3))?;
    if !(200..300).contains(&status) {
        let msg = serde_json::from_str::<serde_json::Value>(&resp_body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
            .unwrap_or_else(|| format!("Server returned HTTP {status}"));
        bail!("{msg}");
    }

    println!("Title set: {clean}");
    Ok(())
}

struct CliVersionGroup {
    harness: eliv_core::HarnessKind,
    path: PathBuf,
    env: std::collections::BTreeMap<String, String>,
    names: Vec<String>,
}

/// Probes unique updatable profile binaries in parallel (deduplicated by canonical binary path).
async fn probe_cli_profile_versions(
    profiles: &std::collections::BTreeMap<String, eliv_core::config::ProfileConfig>,
) -> std::collections::BTreeMap<String, String> {
    let mut by_key: std::collections::BTreeMap<String, CliVersionGroup> =
        std::collections::BTreeMap::new();

    for (name, cfg) in profiles {
        if eliv_providers::provider_for(cfg.harness)
            .version_args()
            .is_none()
        {
            continue;
        }
        let (available, Some(resolved)) =
            eliv_core::profiles::resolve_binary_availability(&cfg.binary)
        else {
            continue;
        };
        if !available {
            continue;
        }
        let path = PathBuf::from(&resolved);
        let key = eliv_core::profiles::canonical_binary_key(&path);
        by_key
            .entry(key)
            .and_modify(|entry| entry.names.push(name.clone()))
            .or_insert_with(|| CliVersionGroup {
                harness: cfg.harness,
                path,
                env: cfg.env.clone(),
                names: vec![name.clone()],
            });
    }

    let mut handles = Vec::with_capacity(by_key.len());
    for (_, group) in by_key {
        let CliVersionGroup {
            harness,
            path,
            env,
            names,
        } = group;
        handles.push(tokio::task::spawn_blocking(move || {
            let ver = eliv_providers::probe_binary_version(
                harness,
                &path,
                &env,
                Duration::from_secs(3),
            );
            (names, ver)
        }));
    }

    let mut out = std::collections::BTreeMap::new();
    for handle in handles {
        if let Ok((names, Some(ver))) = handle.await {
            for name in names {
                out.insert(name, ver.clone());
            }
        }
    }
    out
}
