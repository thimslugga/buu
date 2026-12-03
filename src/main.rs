use std::io::{IsTerminal, Read};
use std::path::PathBuf;

use buu::cli::{Cli, Mode};
use buu::config::{self, Config};
use buu::driver::new_session_id;
use buu::modes::{self, exit};
use buu::{AgentDriver, Approval, DriverOptions, service, sessions, tui};
use clap::Parser;
use tokio::sync::mpsc;

const DEFAULT_ANTHROPIC_MODEL: &str = "anthropic/claude-opus-5-5";

fn main() {
    let cli = Cli::parse();
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("buu: cannot start runtime: {e}");
            std::process::exit(exit::SETUP);
        }
    };
    let code = rt.block_on(run(cli));
    std::process::exit(code);
}

async fn run(cli: Cli) -> i32 {
    let cfg_path = cli.config.clone().or_else(config::config_path);
    let cfg = match cfg_path
        .as_deref()
        .map_or(Ok(Config::default()), Config::load)
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("buu: {e}");
            return exit::SETUP;
        }
    };

    let session_root = sessions::default_dir();
    if cli.list_sessions {
        let list = sessions::list(&session_root);
        if cli.tree {
            for line in sessions::tree(&list) {
                println!("{line}");
            }
        } else {
            for s in &list {
                println!("{}", s.id);
            }
        }
        return exit::OK;
    }

    let mode = cli.mode(std::io::stdin().is_terminal());
    let mut prompt = cli.prompt_text();
    if prompt.is_empty()
        && mode == Mode::Print
        && let Err(e) = std::io::stdin().read_to_string(&mut prompt)
    {
        eprintln!("buu: cannot read stdin: {e}");
        return exit::USAGE;
    }
    if prompt.trim().is_empty() && matches!(mode, Mode::Print | Mode::Json) {
        eprintln!("buu: no prompt given (usage: buu -p <prompt>)");
        return exit::USAGE;
    }

    let session_id = if let Some(id) = &cli.resume {
        id.clone()
    } else if cli.continue_last {
        match sessions::latest(&session_root) {
            Some(s) => s.id,
            None => {
                eprintln!("buu: no saved session to continue");
                return exit::USAGE;
            }
        }
    } else {
        new_session_id()
    };

    // Approvals: interactive modes ask; print and JSON deny unless --yolo.
    let yolo = cli.yolo || cfg.approval.as_deref() == Some("off");
    let (appr_tx, appr_rx) = mpsc::unbounded_channel();
    let approval = match (yolo, mode) {
        (true, _) => Approval::Off,
        (false, Mode::Interactive | Mode::Rpc) => Approval::Ask(appr_tx),
        (false, Mode::Print | Mode::Json) => Approval::Deny,
    };

    let model = cli.model.clone().or(cfg.model.clone()).or_else(|| {
        // The harness default is Bedrock; prefer Anthropic when only its key is present.
        std::env::var_os("ANTHROPIC_API_KEY").map(|_| DEFAULT_ANTHROPIC_MODEL.to_owned())
    });
    let mut skill_dirs = cfg.skills.clone();
    skill_dirs.extend(cli.skills.clone());
    // With the sandbox on, one extension does both protect and wrapping: separate
    // hooks do not run in a dependable order.
    let mut extensions: Vec<std::sync::Arc<dyn buu::Extension>> = Vec::new();
    let sandbox_on = cli.sandbox || cfg.sandbox;
    if !sandbox_on && let Some(p) = buu::protect::from_config(&cfg.protect) {
        extensions.push(std::sync::Arc::new(p));
    }
    let mut tool_dirs: Vec<PathBuf> = buu::cli_tools::default_dir().into_iter().collect();
    tool_dirs.extend(cli.tools.clone());
    for dir in &tool_dirs {
        let (ext, warnings) = buu::cli_tools::extension_from(dir);
        for w in warnings {
            eprintln!("buu: warning: {w}");
        }
        extensions.extend(ext);
    }
    if sandbox_on {
        let Some(bwrap) = buu::sandbox::find_bwrap() else {
            eprintln!(
                "buu: sandbox requested but bwrap is not installed; refusing to run unsandboxed"
            );
            return exit::SETUP;
        };
        let cwd = std::env::current_dir().unwrap_or_default();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let protect = buu::protect::Protect::new(cfg.protect.clone(), cwd.clone(), home.clone());
        let rw = buu::sandbox::expand_rw(&cfg.sandbox_rw, home.as_deref());
        let sb = buu::sandbox::ShellSandbox::new(bwrap, cwd, rw, &protect, &cfg.protect)
            .offline(cfg.sandbox_offline);
        // The sandbox extension also enforces `protect`, in the right order.
        let guard = (!cfg.protect.is_empty()).then_some(protect);
        extensions.push(std::sync::Arc::new(buu::sandbox::SandboxExtension(
            sb, guard,
        )));
    }
    // Names for the sidebar of the interactive UI.
    let mcp_path = cli.mcp.clone().or(cfg.mcp_servers.clone());
    let mcp_names = mcp_path
        .as_deref()
        .map(config::mcp_server_names)
        .unwrap_or_default();
    let skill_names = if skill_dirs.is_empty() {
        // The harness default.
        config::skill_names(&[PathBuf::from(".agent/skills")])
    } else {
        config::skill_names(&skill_dirs)
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let policy = cli.policy.clone().or(cfg.policy.clone()).map(|p| {
        // A leading `~/` in the config means the home directory.
        match (p.strip_prefix("~"), &home) {
            (Ok(rest), Some(h)) => h.join(rest),
            _ => p,
        }
    });
    let monty = cfg.monty.unwrap_or(true);
    let mut notices = Vec::new();
    if monty && !monty_worker_found() {
        notices.push(
            "programmatic_tool_caller runs its Python interpreter inside buu, without crash \
             isolation. For a separate worker process: cargo install monty-runtime --version \
             1.5.0 --locked. To turn the tool off: monty = false in config.toml."
                .to_owned(),
        );
    }
    let opts = DriverOptions {
        model: model.clone(),
        sessions: !cli.no_session,
        session_id: Some(session_id.clone()),
        mcp_servers: mcp_path,
        skill_dirs,
        parent_instructions: buu::instructions::render(&buu::instructions::from_parents(
            &std::env::current_dir().unwrap_or_default(),
        )),
        instructions: cfg.instructions.clone(),
        approval,
        policy,
        subagent: cfg.subagent.unwrap_or(true),
        monty,
        extensions,
        ..Default::default()
    };
    let driver = match AgentDriver::new(opts).await {
        Ok(d) => d,
        Err(e) => {
            eprintln!("buu: {e}");
            return exit::SETUP;
        }
    };
    let svc = service::spawn(driver);

    let cancel = svc.cancel.clone();
    tokio::spawn(async move {
        // Interactive mode handles Ctrl-C itself in raw mode; this serves the others.
        while tokio::signal::ctrl_c().await.is_ok() {
            cancel.notify_one();
        }
    });

    match mode {
        Mode::Print | Mode::Json => {
            modes::run_oneshot(
                svc,
                prompt,
                mode == Mode::Json,
                &mut std::io::stdout(),
                &mut std::io::stderr(),
            )
            .await
        }
        Mode::Rpc => {
            let stdin = tokio::io::BufReader::new(tokio::io::stdin());
            modes::serve_rpc(svc, appr_rx, session_id, stdin, tokio::io::stdout()).await
        }
        Mode::Interactive => {
            let initial = (!prompt.trim().is_empty()).then_some(prompt);
            let prompts_dir: Option<PathBuf> = config::prompts_dir();
            let model = model.unwrap_or_else(|| "bedrock (default)".into());
            let theme = match cfg.theme.as_deref() {
                None => tui::Theme::default(),
                Some(name) => tui::Theme::by_name(name).unwrap_or_else(|| {
                    eprintln!("buu: warning: unknown theme {name:?} in the config");
                    tui::Theme::default()
                }),
            };
            let opts = tui::Options {
                model,
                session: session_id,
                initial_prompt: initial,
                prompts_dir,
                session_root,
                theme,
                sidebar: cfg.sidebar.unwrap_or(true),
                mcp: mcp_names,
                skills: skill_names,
                notices,
            };
            match tui::run(svc, appr_rx, opts).await {
                Ok(()) => exit::OK,
                Err(e) => {
                    eprintln!("buu: terminal error: {e}");
                    exit::AGENT_ERROR
                }
            }
        }
    }
}

/// True when the harness can run Monty in a worker process: `MONTY_BIN` names a
/// file, or `monty` is on the `PATH`.
fn monty_worker_found() -> bool {
    if std::env::var_os("MONTY_BIN").is_some_and(|p| PathBuf::from(p).is_file()) {
        return true;
    }
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("monty").is_file()))
}
