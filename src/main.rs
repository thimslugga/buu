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
            report(format_args!("cannot start runtime: {e}"));
            std::process::exit(exit::SETUP);
        }
    };
    let code = rt.block_on(run(cli));
    std::process::exit(code);
}

async fn run(cli: Cli) -> i32 {
    let cfg = match load_config(&cli) {
        Ok(c) => c,
        Err(code) => return code,
    };

    let session_root = sessions::default_dir();
    if cli.list_sessions {
        list_sessions(&session_root, cli.tree);
        return exit::OK;
    }

    let mode = cli.mode(std::io::stdin().is_terminal());
    let (prompt, session_id) = match (read_prompt(&cli, mode), pick_session(&cli, &session_root)) {
        (Ok(prompt), Ok(id)) => (prompt, id),
        (Err(code), _) | (_, Err(code)) => return code,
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
    let extensions = match extensions(&cli, &cfg) {
        Ok(list) => list,
        Err(code) => return code,
    };
    let mcp_path = cli.mcp.clone().or(cfg.mcp_servers.clone());
    let (mcp_names, skill_names) = sidebar_names(mcp_path.as_deref(), &skill_dirs);
    let policy = policy_path(&cli, &cfg);
    let monty = cfg.monty.unwrap_or(true);
    let notices = monty_notices(monty);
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
            report(e);
            return exit::SETUP;
        }
    };
    let svc = service::spawn(driver);

    cancel_on_ctrl_c(svc.cancel.clone());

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
            let opts = tui::Options {
                model: model.unwrap_or_else(|| "bedrock (default)".into()),
                session: session_id,
                initial_prompt: (!prompt.trim().is_empty()).then_some(prompt),
                prompts_dir: config::prompts_dir(),
                session_root,
                theme: theme_from(&cfg),
                sidebar: cfg.sidebar.unwrap_or(true),
                mcp: mcp_names,
                skills: skill_names,
                notices,
            };
            match tui::run(svc, appr_rx, opts).await {
                Ok(()) => exit::OK,
                Err(e) => {
                    report(format_args!("terminal error: {e}"));
                    exit::AGENT_ERROR
                }
            }
        }
    }
}

/// Loads the config file. On failure it reports the error and gives the exit code.
fn load_config(cli: &Cli) -> Result<Config, i32> {
    let path = cli.config.clone().or_else(config::config_path);
    path.as_deref()
        .map_or(Ok(Config::default()), Config::load)
        .map_err(|e| {
            report(e);
            exit::SETUP
        })
}

/// Prints the saved sessions, as a list of ids or as a tree of forks.
fn list_sessions(root: &std::path::Path, tree: bool) {
    let list = sessions::list(root);
    if tree {
        for line in sessions::tree(&list) {
            print_line(line);
        }
    } else {
        for s in &list {
            print_line(&s.id);
        }
    }
}

/// The prompt from the command line, or from stdin in print mode. Print and JSON
/// modes need one.
fn read_prompt(cli: &Cli, mode: Mode) -> Result<String, i32> {
    let mut prompt = cli.prompt_text();
    if prompt.is_empty()
        && mode == Mode::Print
        && let Err(e) = std::io::stdin().read_to_string(&mut prompt)
    {
        report(format_args!("cannot read stdin: {e}"));
        return Err(exit::USAGE);
    }
    if prompt.trim().is_empty() && matches!(mode, Mode::Print | Mode::Json) {
        report("no prompt given (usage: buu -p <prompt>)");
        return Err(exit::USAGE);
    }
    Ok(prompt)
}

/// The session to use: the one named, the latest one, or a new one.
fn pick_session(cli: &Cli, root: &std::path::Path) -> Result<String, i32> {
    if let Some(id) = &cli.resume {
        return Ok(id.clone());
    }
    if !cli.continue_last {
        return Ok(new_session_id());
    }
    sessions::latest(root).map(|s| s.id).ok_or_else(|| {
        report("no saved session to continue");
        exit::USAGE
    })
}

/// The compiled-in extensions that the options turn on: path protection,
/// command-line tools and the shell sandbox.
fn extensions(cli: &Cli, cfg: &Config) -> Result<Vec<std::sync::Arc<dyn buu::Extension>>, i32> {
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
            report(format_args!("warning: {w}"));
        }
        extensions.extend(ext);
    }
    if sandbox_on {
        let Some(bwrap) = buu::sandbox::find_bwrap() else {
            report("sandbox requested but bwrap is not installed; refusing to run unsandboxed");
            return Err(exit::SETUP);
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
    Ok(extensions)
}

/// Names of the MCP servers and of the skills, for the sidebar of the interactive UI.
fn sidebar_names(
    mcp_path: Option<&std::path::Path>,
    skill_dirs: &[PathBuf],
) -> (Vec<String>, Vec<String>) {
    let mcp = mcp_path.map(config::mcp_server_names).unwrap_or_default();
    let skills = if skill_dirs.is_empty() {
        // The harness default.
        config::skill_names(&[PathBuf::from(".agent/skills")])
    } else {
        config::skill_names(skill_dirs)
    };
    (mcp, skills)
}

/// The Cedar policy file from the command line or the config. A leading `~/`
/// means the home directory.
fn policy_path(cli: &Cli, cfg: &Config) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    cli.policy
        .clone()
        .or(cfg.policy.clone())
        .map(|p| match (p.strip_prefix("~"), &home) {
            (Ok(rest), Some(h)) => h.join(rest),
            _ => p,
        })
}

/// Notes for the start of the interactive UI about how Monty runs.
fn monty_notices(monty: bool) -> Vec<String> {
    if !monty || monty_worker_found() {
        return Vec::new();
    }
    vec![
        "programmatic_tool_caller runs its Python interpreter inside buu, without crash \
         isolation. For a separate worker process: cargo install monty-runtime --version \
         1.5.0 --locked. To turn the tool off: monty = false in config.toml."
            .to_owned(),
    ]
}

/// Cancels the current run on Ctrl-C. Interactive mode handles the key itself in
/// raw mode. This serves the other modes.
fn cancel_on_ctrl_c(cancel: std::sync::Arc<tokio::sync::Notify>) {
    tokio::spawn(async move {
        while tokio::signal::ctrl_c().await.is_ok() {
            cancel.notify_one();
        }
    });
}

/// The theme that the config names. An unknown name gives a warning and the default.
fn theme_from(cfg: &Config) -> tui::Theme {
    match cfg.theme.as_deref() {
        None => tui::Theme::default(),
        Some(name) => tui::Theme::by_name(name).unwrap_or_else(|| {
            report(format_args!(
                "warning: unknown theme {name:?} in the config"
            ));
            tui::Theme::default()
        }),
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

/// Writes one line of command output to stdout.
#[expect(
    clippy::print_stdout,
    reason = "the CLI front end writes its results to stdout"
)]
fn print_line(line: impl std::fmt::Display) {
    println!("{line}");
}

/// Writes one `buu:`-prefixed message to stderr.
#[expect(
    clippy::print_stderr,
    reason = "the CLI front end reports errors on stderr"
)]
fn report(message: impl std::fmt::Display) {
    eprintln!("buu: {message}");
}
