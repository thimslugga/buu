use std::io::{IsTerminal, Read};
use std::path::PathBuf;

use buu::cli::{AccountProvider, Cli, Mode, Sub};
use buu::modes;
use buu_agent::driver::new_session_id;
use buu_agent::{AgentDriver, Approval, DriverOptions, exit, service};
use buu_config::config::{self, Config};
use buu_config::sessions;
use tokio::sync::mpsc;

const DEFAULT_ANTHROPIC_MODEL: &str = "anthropic/claude-opus-5-5";

fn main() {
    let cli = Cli::try_parse_checked(std::env::args_os()).unwrap_or_else(|e| e.exit());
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

/// Runs `login` or `logout`. `None` for any other command.
async fn account_command(cli: &Cli) -> Option<i32> {
    let result = match cli.command? {
        Sub::Acp => return None,
        Sub::Login {
            provider: AccountProvider::Chatgpt,
            device,
        } => buu_agent::chatgpt::sign_in(device, print_line)
            .await
            .map(|()| "Signed in to ChatGPT.".to_owned()),
        Sub::Logout {
            provider: AccountProvider::Chatgpt,
        } => buu_agent::chatgpt::sign_out().await,
    };
    Some(match result {
        Ok(text) => {
            print_line(text);
            if matches!(cli.command, Some(Sub::Login { .. })) {
                after_login(cli);
            }
            exit::OK
        }
        Err(e) => {
            report(e);
            exit::SETUP
        }
    })
}

/// Tells the user how buu starts after a sign-in. When another model is set, it offers
/// to save the model of the subscription as the default.
fn after_login(cli: &Cli) {
    let default = buu_agent::chatgpt::DEFAULT_MODEL;
    let path = cli.config.clone().or_else(config::config_path);
    let in_file = path
        .as_deref()
        .and_then(|p| Config::load_with_agent(Some(p), None, None).ok())
        .and_then(|cfg| cfg.model);
    let current = cli
        .model
        .clone()
        .or(in_file)
        .or_else(|| model_default().map(|(model, _)| model.to_owned()));
    if let Some(model) = current.filter(|m| buu_agent::chatgpt::name(m).is_some()) {
        print_line(format_args!("buu now starts with {model}."));
        return;
    }
    let hint = format!("Start buu with `buu --model {default}`.");
    let (Some(path), true) = (path, std::io::stdin().is_terminal()) else {
        print_line(hint);
        return;
    };
    print_line(format_args!("Make {default} the default model? [Y/n]"));
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() || !is_yes(&answer) {
        print_line(hint);
        return;
    }
    match buu_config::settings::save(&path, "model", default) {
        Ok(()) => print_line(format_args!(
            "Saved model = \"{default}\" in {}. Start it with `buu`.",
            path.display()
        )),
        Err(e) => report(e),
    }
}

/// An empty answer or a yes.
fn is_yes(answer: &str) -> bool {
    matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "" | "y" | "yes"
    )
}

/// Whether a new session starts with the banner. A session that comes back has a
/// conversation that fills the screen.
fn show_banner(cfg: &config::Config, cli: &Cli) -> bool {
    cfg.banner.unwrap_or(true) && !cli.continue_last && cli.resume.is_none()
}

/// The key of the terminal panel, or `None` when `terminal = false` turns it off.
fn terminal_key(cfg: &config::Config) -> Option<String> {
    cfg.terminal.unwrap_or(true).then(|| {
        cfg.terminal_key
            .clone()
            .unwrap_or_else(|| "ctrl-t".to_owned())
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "the one place that builds each mode from the options and the configuration"
)]
async fn run(cli: Cli) -> i32 {
    if let Some(code) = account_command(&cli).await {
        return code;
    }
    let cfg = match load_config(&cli, cli.agent.as_deref()) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let session_root = sessions::default_dir();
    if cli.list_sessions {
        list_sessions(&session_root, cli.tree);
        return exit::OK;
    }

    let mode = cli.mode(std::io::stdin().is_terminal());
    if mode == Mode::Acp {
        return serve_acp(cli, cfg).await;
    }
    let (prompt, session_id) = match (read_prompt(&cli, mode), pick_session(&cli, &session_root)) {
        (Ok(prompt), Ok(id)) => (prompt, id),
        (Err(code), _) | (_, Err(code)) => return code,
    };

    // Approvals: interactive modes ask; print and JSON deny unless --yolo.
    let (appr_tx, appr_rx) = mpsc::unbounded_channel();
    let appr_tx_for_loader = appr_tx.clone();
    let approval = match (yolo(&cli, &cfg), mode) {
        (true, _) => Approval::Off,
        (false, Mode::Interactive | Mode::Rpc | Mode::Acp) => Approval::Ask(appr_tx),
        (false, Mode::Print | Mode::Json) => Approval::Deny,
    };

    let opts = match driver_options(&cli, &cfg, approval, session_id.clone()) {
        Ok(opts) => opts,
        Err(code) => return code,
    };
    let model = opts.model.clone();
    let (mcp_names, skill_names) = sidebar_names(opts.mcp_servers.as_deref(), &opts.skill_dirs);
    let mut notices = monty_notices(opts.monty);
    notices.extend(agent_notice(cli.agent.as_deref(), &cfg));
    let driver = match AgentDriver::new(opts).await {
        Ok(d) => d,
        Err(e) => {
            report_start(e, model.as_deref());
            return exit::SETUP;
        }
    };
    let svc = spawn_service(driver, &cli, mode, appr_tx_for_loader);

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
        // Handled before the driver is built.
        Mode::Acp => exit::USAGE,
        Mode::Interactive => {
            let opts = buu_tui::Options {
                model: model.unwrap_or_else(|| "bedrock (default)".into()),
                session: session_id,
                initial_prompt: (!prompt.trim().is_empty()).then_some(prompt),
                command_dirs: command_dirs(),
                session_root,
                theme: theme_from(&cfg),
                sidebar: cfg.sidebar.unwrap_or(true),
                mcp: mcp_names,
                skills: skill_names,
                notices,
                settings: settings_rows(
                    &cli,
                    cli.agent.as_deref(),
                    config::agents_dir().as_deref(),
                    &cfg,
                ),
                agent: cli.agent.clone(),
                config_path: config_file(&cli),
                ephemeral_session: cli.ephemeral_session,
                banner: show_banner(&cfg, &cli),
                terminal: terminal_key(&cfg),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                protect: buu_agent::protect::Protect::new(
                    cfg.protect.clone(),
                    std::env::current_dir().unwrap_or_default(),
                    std::env::var_os("HOME").map(PathBuf::from),
                ),
            };
            match buu_tui::run(svc, appr_rx, opts).await {
                Ok(()) => exit::OK,
                Err(e) => {
                    report(format_args!("terminal error: {e}"));
                    exit::AGENT_ERROR
                }
            }
        }
    }
}

/// Starts the agent task. Only the interactive UI can switch the agent profile.
fn spawn_service(
    driver: AgentDriver,
    cli: &Cli,
    mode: Mode,
    approvals: mpsc::UnboundedSender<buu_agent::ApprovalRequest>,
) -> service::Service {
    if mode != Mode::Interactive {
        return service::spawn(driver);
    }
    let shared = std::sync::Arc::new(cli.clone());
    let ask = Approval::Ask(approvals);
    service::spawn_with(
        driver,
        std::sync::Arc::new(move |name| {
            load_agent(&shared, name, config::agents_dir().as_deref(), &ask)
        }),
    )
}

/// True when tools run without asking: `--yolo`, or `approval = "off"` in the config.
fn yolo(cli: &Cli, cfg: &Config) -> bool {
    cli.yolo || cfg.approval.as_deref() == Some("off")
}

/// The driver options from the command line and the config. Paths that depend on
/// the working directory are resolved against the current one.
fn driver_options(
    cli: &Cli,
    cfg: &Config,
    approval: Approval,
    session_id: String,
) -> Result<DriverOptions, i32> {
    // The harness default is Bedrock; prefer Anthropic when only its key is present.
    let model = cli
        .model
        .clone()
        .or(cfg.model.clone())
        .or_else(|| model_default().map(|(model, _)| model.to_owned()));
    let cwd = std::env::current_dir().unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let (skill_dirs, mcp_servers) = skills_and_mcp(cli, cfg, home.as_deref());
    let skill_dirs = config::skill_dirs(skill_dirs, config::user_skills_dir(), &cwd);
    Ok(DriverOptions {
        model,
        effort: cli.model_effort.clone().or(cfg.model_effort.clone()),
        sessions: !cli.ephemeral_session,
        session_id: Some(session_id),
        mcp_servers,
        skill_dirs,
        parent_instructions: buu_config::instructions::render(
            &buu_config::instructions::load_with_user(&cwd, config::user_instructions().as_deref()),
        ),
        instructions: cfg.instructions.clone(),
        approval,
        policy: policy_path(cli, cfg),
        subagent: cfg.subagent.unwrap_or(true),
        monty: cfg.monty.unwrap_or(true),
        todos: cfg.todos.unwrap_or(true),
        ponytail: ponytail_level(cfg)?,
        builtin_tools: tools_for(cfg),
        extensions: extensions(cli, cfg)?,
        ..Default::default()
    })
}

/// The default ponytail level of the config. The config parser has checked the value.
fn ponytail_level(cfg: &Config) -> Result<buu_agent::ponytail::Level, i32> {
    let Some(name) = cfg.ponytail.as_deref() else {
        return Ok(buu_agent::ponytail::Level::Off);
    };
    buu_agent::ponytail::Level::parse(name).ok_or_else(|| {
        report(format_args!("ponytail: unknown level {name}"));
        exit::USAGE
    })
}

/// Serves the Agent Client Protocol on stdin and stdout. Each `session/new`
/// moves the process to the client's directory and builds an agent there.
async fn serve_acp(mut cli: Cli, cfg: Config) -> i32 {
    // The working directory changes, so paths from the command line are fixed now.
    let fix = |p: &mut PathBuf| {
        if let Ok(abs) = std::path::absolute(&*p) {
            *p = abs;
        }
    };
    cli.mcp.iter_mut().for_each(fix);
    cli.policy.iter_mut().for_each(fix);
    cli.skills.iter_mut().for_each(fix);
    cli.tools.iter_mut().for_each(fix);
    let shared = std::sync::Arc::new((cli, cfg));

    let new_session =
        move |cwd: PathBuf, saved: Option<String>, approvals: mpsc::UnboundedSender<_>| {
            let shared = shared.clone();
            async move {
                let (cli, cfg) = &*shared;
                std::env::set_current_dir(&cwd)
                    .map_err(|e| format!("cannot enter {}: {e}", cwd.display()))?;
                let approval = if yolo(cli, cfg) {
                    Approval::Off
                } else {
                    Approval::Ask(approvals)
                };
                let load = saved.is_some();
                if let Some(id) = &saved {
                    check_saved_session(cli, id)?;
                }
                let id = saved.unwrap_or_else(new_session_id);
                let opts = driver_options(cli, cfg, approval, id.clone()).map_err(|_| {
                    "cannot set up the agent; buu wrote the reason to stderr".to_owned()
                })?;
                let mut driver = AgentDriver::new(opts).await.map_err(|e| e.to_string())?;
                let history = if load {
                    driver.history().await.map_err(|e| e.to_string())?
                } else {
                    Vec::new()
                };
                Ok(buu_acp::Started {
                    id,
                    service: service::spawn(driver),
                    history,
                })
            }
        };
    let stdin = tokio::io::BufReader::new(tokio::io::stdin());
    buu_acp::serve_acp(stdin, tokio::io::stdout(), new_session).await
}

/// Checks that `id` names a session saved in the working directory.
fn check_saved_session(cli: &Cli, id: &str) -> Result<(), String> {
    if cli.ephemeral_session {
        return Err("sessions are off (--ephemeral-session); nothing to load".to_owned());
    }
    // The id becomes a directory name. It must not lead anywhere else.
    let plain = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !plain || !sessions::default_dir().join(id).is_dir() {
        return Err(format!("no saved session {id} in this directory"));
    }
    Ok(())
}

/// The directories of command files: the project first, then the user.
fn command_dirs() -> Vec<(buu_tui::commands::CommandSource, PathBuf)> {
    use buu_tui::commands::CommandSource::{Project, User};
    let cwd = std::env::current_dir().unwrap_or_default();
    std::iter::once((Project, cwd.join(".agent/commands")))
        .chain(config::prompts_dir().map(|d| (User, d)))
        .collect()
}

/// The configuration file that the command line or the default names.
fn config_file(cli: &Cli) -> Option<PathBuf> {
    cli.config.clone().or_else(config::config_path)
}

/// The rows of `/config`: each key with its value and where the value comes from.
/// The file and the profile are read again, because the loaded `Config` has lost
/// which of them set a key.
fn settings_rows(
    cli: &Cli,
    agent: Option<&str>,
    agents: Option<&std::path::Path>,
    cfg: &Config,
) -> Vec<buu_config::settings::Setting> {
    let file = config_file(cli).and_then(|p| config::read_table(&p).ok().flatten());
    let profile = agent.and_then(|name| {
        let path = agents?.join(format!("{name}.toml"));
        Some((name, config::read_table(&path).ok().flatten()?))
    });
    let mut flags = Vec::new();
    // The environment variable, when no option is given, is the source.
    let model_label = if option_given(std::env::args_os(), "--model", Some("-m")) {
        "--model"
    } else {
        "BUU_HARNESS_MODEL"
    };
    if let Some(model) = &cli.model {
        flags.push(("model", model.clone(), model_label.to_owned()));
    } else if cfg.model.is_none()
        && let Some((model, from)) = model_default()
    {
        flags.push(("model", model.to_owned(), from.to_owned()));
    }
    if let Some(effort) = &cli.model_effort {
        let label = if option_given(std::env::args_os(), "--model-effort", None) {
            "--model-effort"
        } else {
            "BUU_HARNESS_MODEL_EFFORT_LEVEL"
        };
        flags.push(("model_effort", effort.clone(), label.to_owned()));
    }
    buu_config::settings::describe(
        file.as_ref(),
        profile.as_ref().map(|(name, table)| (*name, table)),
        &flags,
    )
}

/// Reports a failed start. With another model set, it names the model of a stored
/// sign-in.
fn report_start(error: impl std::fmt::Display, model: Option<&str>) {
    report(error);
    let other = model.is_none_or(|m| buu_agent::chatgpt::name(m).is_none());
    let signed_in =
        buu_agent::chatgpt::auth_dir().is_some_and(|d| buu_agent::chatgpt::signed_in(&d));
    if other && signed_in {
        report(format_args!(
            "you are signed in to ChatGPT: try `buu --model {}`",
            buu_agent::chatgpt::DEFAULT_MODEL
        ));
    }
}

/// The model that start-up picks when none is set, and what it comes from.
fn model_default() -> Option<(&'static str, &'static str)> {
    let signed_in =
        buu_agent::chatgpt::auth_dir().is_some_and(|d| buu_agent::chatgpt::signed_in(&d));
    pick_default(std::env::var_os("ANTHROPIC_API_KEY").is_some(), signed_in)
}

/// Anthropic when its key is present, then the `ChatGPT` subscription when the user is
/// signed in. `None` leaves the default of the harness, which is Bedrock.
fn pick_default(anthropic_key: bool, signed_in: bool) -> Option<(&'static str, &'static str)> {
    if anthropic_key {
        Some((DEFAULT_ANTHROPIC_MODEL, "ANTHROPIC_API_KEY"))
    } else if signed_in {
        Some((buu_agent::chatgpt::DEFAULT_MODEL, buu_agent::chatgpt::LOGIN))
    } else {
        None
    }
}

/// Loads the config file. On failure it reports the error and gives the exit code.
fn load_config(cli: &Cli, agent: Option<&str>) -> Result<Config, i32> {
    // The default file can be absent. A file that the user named cannot: the defaults in
    // its place would start buu without the sandbox, the protected paths and the policy.
    if let Some(named) = &cli.config
        && !named.is_file()
    {
        report(format_args!(
            "{}: no such configuration file",
            named.display()
        ));
        return Err(exit::SETUP);
    }
    let path = cli.config.clone().or_else(config::config_path);
    let agents = config::agents_dir();
    Config::load_with_agent(path.as_deref(), agents.as_deref(), agent).map_err(|e| {
        report(e);
        exit::SETUP
    })
}

/// Loads an agent profile again, for `/agent`: the config file with the profile over
/// it, the command-line options over that, and what the UI shows for the result.
/// `ask` is the approval of the mode, which `--yolo` and `approval = "off"` replace.
fn load_agent(
    cli: &Cli,
    name: Option<&str>,
    agents: Option<&std::path::Path>,
    ask: &Approval,
) -> Result<service::Loaded, String> {
    let cfg = Config::load_with_agent(config_file(cli).as_deref(), agents, name)?;
    let approval = if yolo(cli, &cfg) {
        Approval::Off
    } else {
        ask.clone()
    };
    let opts = driver_options(cli, &cfg, approval, String::new())
        .map_err(|_| "cannot set up the agent; buu wrote the reason to stderr".to_owned())?;
    let (mcp, skills) = sidebar_names(opts.mcp_servers.as_deref(), &opts.skill_dirs);
    let info = service::AgentInfo {
        name: name.map(str::to_owned),
        description: cfg.description.clone(),
        model: opts.model.clone(),
        theme: cfg.theme.clone(),
        sidebar: cfg.sidebar.unwrap_or(true),
        mcp,
        skills,
        settings: settings_rows(cli, name, agents, &cfg),
    };
    Ok(service::Loaded { opts, info })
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

/// True when `args` has the option `long`, as `--long VALUE` or `--long=VALUE`, or its
/// short form. The arguments stay as the system gives them: one that is not Unicode is
/// a path, and no option.
fn option_given(
    args: impl IntoIterator<Item = std::ffi::OsString>,
    long: &str,
    short: Option<&str>,
) -> bool {
    args.into_iter().any(|arg| {
        let Some(arg) = arg.to_str() else {
            return false;
        };
        arg.strip_prefix(long)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
            || short.is_some_and(|s| !arg.starts_with("--") && arg.starts_with(s))
    })
}

/// The session to use: the one named, the latest one, or a new one.
fn pick_session(cli: &Cli, root: &std::path::Path) -> Result<String, i32> {
    if let Some(id) = &cli.resume {
        // An id that is not saved would open a new and empty session under that id.
        if cli.ephemeral_session || !root.join(id).is_dir() {
            report(format_args!(
                "no saved session {id} in this directory: see `buu --list-sessions`"
            ));
            return Err(exit::USAGE);
        }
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
fn extensions(
    cli: &Cli,
    cfg: &Config,
) -> Result<Vec<std::sync::Arc<dyn buu_agent::Extension>>, i32> {
    // With the sandbox on, one extension does both protect and wrapping: separate
    // hooks do not run in a dependable order.
    let mut extensions: Vec<std::sync::Arc<dyn buu_agent::Extension>> = Vec::new();
    let sandbox_on = cli.sandbox || cfg.sandbox;
    if cfg.sandbox_offline && !sandbox_on {
        // Without the sandbox the shell keeps the network.
        report("sandbox_offline = true needs the sandbox: set sandbox = true or pass --sandbox");
        return Err(exit::SETUP);
    }
    if !sandbox_on && let Some(p) = buu_agent::protect::from_config(&cfg.protect) {
        extensions.push(std::sync::Arc::new(p));
    }
    let mut tool_dirs: Vec<PathBuf> = buu_agent::cli_tools::default_dir().into_iter().collect();
    tool_dirs.extend(cli.tools.clone());
    for dir in &tool_dirs {
        let (ext, warnings) = buu_agent::cli_tools::extension_from(dir);
        for w in warnings {
            report(format_args!("warning: {w}"));
        }
        extensions.extend(ext);
    }
    if sandbox_on {
        let Some(bwrap) = buu_agent::sandbox::find_bwrap() else {
            report("sandbox requested but bwrap is not installed; refusing to run unsandboxed");
            return Err(exit::SETUP);
        };
        let cwd = std::env::current_dir().unwrap_or_default();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let protect =
            buu_agent::protect::Protect::new(cfg.protect.clone(), cwd.clone(), home.clone());
        let rw = buu_agent::sandbox::expand_rw(&cfg.sandbox_rw, home.as_deref());
        let sb = buu_agent::sandbox::ShellSandbox::new(bwrap, cwd, rw, &protect, &cfg.protect)
            .offline(cfg.sandbox_offline);
        // A language server runs in the same sandbox as `shell`.
        let shell_box = sb.clone();
        let wrap: buu_agent::lsp::Wrap = std::sync::Arc::new(move |c| shell_box.wrap(c));
        extensions.extend(lsp_extension(cfg, Some(wrap)));
        // The sandbox extension also enforces `protect`, in the right order.
        let guard = (!cfg.protect.is_empty()).then_some(protect);
        extensions.push(std::sync::Arc::new(buu_agent::sandbox::SandboxExtension(
            sb, guard,
        )));
    }
    if !sandbox_on {
        extensions.extend(lsp_extension(cfg, None));
    }
    if cfg.syntax.unwrap_or(true) {
        extensions.push(syntax_extension(cfg));
    }
    Ok(extensions)
}

/// The `builtin_tools` of the driver. With `sandbox_offline`, the model gets no
/// `web_fetch` and `web_search`. The first fetches from the process and not through the
/// sandbox, and the second asks a provider over the network.
fn tools_for(cfg: &Config) -> Option<Vec<String>> {
    if !cfg.sandbox_offline {
        return cfg.builtin_tools.clone();
    }
    let mut tools = cfg.builtin_tools.clone().unwrap_or_else(|| {
        ["read", "write", "edit", "shell"]
            .map(str::to_owned)
            .to_vec()
    });
    tools.retain(|t| t != "web_fetch" && t != "web_search");
    Some(tools)
}

/// The working directory and the protected paths, for an extension that reads files.
fn root_and_protect(cfg: &Config) -> (PathBuf, buu_agent::protect::Protect) {
    let root = std::env::current_dir().unwrap_or_default();
    let protect = buu_agent::protect::Protect::new(
        cfg.protect.clone(),
        root.clone(),
        std::env::var_os("HOME").map(PathBuf::from),
    );
    (root, protect)
}

/// The language server extension, when the config lists a server.
fn lsp_extension(
    cfg: &Config,
    wrap: Option<buu_agent::lsp::Wrap>,
) -> Option<std::sync::Arc<dyn buu_agent::Extension>> {
    let (root, protect) = root_and_protect(cfg);
    buu_agent::lsp::LspExtension::new(cfg.lsp.clone(), root, protect, wrap)
        .map(|e| std::sync::Arc::new(e) as std::sync::Arc<dyn buu_agent::Extension>)
}

/// The tree-sitter tools and the syntax check.
fn syntax_extension(cfg: &Config) -> std::sync::Arc<dyn buu_agent::Extension> {
    let (root, protect) = root_and_protect(cfg);
    std::sync::Arc::new(buu_agent::syntax::SyntaxExtension::new(root, protect))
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
        .as_ref()
        .or(cfg.policy.as_ref())
        .map(|p| config::expand_home(p, home.as_deref()))
}

/// The skill directories and the MCP file of the config and the command line. A leading
/// `~/` in the config means the home directory.
fn skills_and_mcp(
    cli: &Cli,
    cfg: &Config,
    home: Option<&std::path::Path>,
) -> (Vec<PathBuf>, Option<PathBuf>) {
    let at_home = |p: &PathBuf| config::expand_home(p, home);
    let skills = cfg
        .skills
        .iter()
        .map(at_home)
        .chain(cli.skills.iter().cloned())
        .collect();
    let mcp = cli
        .mcp
        .clone()
        .or_else(|| cfg.mcp_servers.as_ref().map(at_home));
    (skills, mcp)
}

/// Notes for the start of the interactive UI about how Monty runs.
/// Names the agent profile in use, with its description when it has one.
fn agent_notice(name: Option<&str>, cfg: &Config) -> Option<String> {
    let name = name?;
    Some(match &cfg.description {
        Some(description) => format!("agent profile: {name} ({description})"),
        None => format!("agent profile: {name}"),
    })
}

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
fn theme_from(cfg: &Config) -> buu_tui::Theme {
    match cfg.theme.as_deref() {
        None => buu_tui::Theme::default(),
        Some(name) => buu_tui::Theme::by_name(name).unwrap_or_else(|| {
            report(format_args!(
                "warning: unknown theme {name:?} in the config"
            ));
            buu_tui::Theme::default()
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

/// Writes one line of command output to stdout. A reader that went away, as in
/// `buu --list-sessions | head -1`, ends the program with success.
fn print_line(line: impl std::fmt::Display) {
    use std::io::Write as _;
    if let Err(e) = writeln!(std::io::stdout().lock(), "{line}")
        && e.kind() == std::io::ErrorKind::BrokenPipe
    {
        std::process::exit(exit::OK);
    }
}

/// Writes one `buu:`-prefixed message to stderr. Nothing can report a failed write there.
fn report(message: impl std::fmt::Display) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr().lock(), "buu: {message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_is_found_by_its_whole_name() {
        let given = |args: &[&str], long: &str, short: Option<&str>| {
            option_given(args.iter().map(std::ffi::OsString::from), long, short)
        };
        assert!(given(&["buu", "--model", "x"], "--model", Some("-m")));
        assert!(given(&["buu", "--model=x"], "--model", Some("-m")));
        assert!(given(&["buu", "-m", "x"], "--model", Some("-m")));
        assert!(given(&["buu", "-mx"], "--model", Some("-m")));
        // `--model-effort` is another option, and `--mcp` does not start with `-m`.
        assert!(!given(
            &["buu", "--model-effort", "high"],
            "--model",
            Some("-m")
        ));
        assert!(!given(&["buu", "--mcp", "x"], "--model", Some("-m")));
        assert!(given(
            &["buu", "--model-effort=high"],
            "--model-effort",
            None
        ));
    }

    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_unicode_is_no_option() {
        use std::os::unix::ffi::OsStringExt as _;
        let path = std::ffi::OsString::from_vec(b"/data/caf\xe9/skills".to_vec());
        assert!(!option_given(
            ["--skills".into(), path],
            "--model",
            Some("-m")
        ));
    }

    #[test]
    fn resume_takes_only_a_session_that_is_saved() {
        use clap::Parser as _;
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("4d85b4a9")).unwrap();
        let pick = |args: &[&str]| pick_session(&Cli::parse_from(args), root.path());
        assert_eq!(
            pick(&["buu", "--resume", "4d85b4a9"]),
            Ok("4d85b4a9".to_owned())
        );
        // One character short: no new session opens under the wrong id.
        assert_eq!(pick(&["buu", "--resume", "4d85b4a"]), Err(exit::USAGE));
        // With sessions off, nothing is saved to resume.
        assert_eq!(
            pick(&["buu", "--resume", "4d85b4a9", "--ephemeral-session"]),
            Err(exit::USAGE)
        );
    }

    #[test]
    fn a_named_config_file_that_is_missing_stops_the_start() {
        use clap::Parser as _;
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("absent.toml");
        let cli = Cli::parse_from(["buu".as_ref(), "--config".as_ref(), missing.as_os_str()]);
        assert_eq!(load_config(&cli, None).err(), Some(exit::SETUP));
        // The same file, once it is there, loads.
        std::fs::write(&missing, "sandbox = true\n").unwrap();
        assert!(load_config(&cli, None).is_ok_and(|cfg| cfg.sandbox));
    }

    #[test]
    fn the_default_model_follows_the_credentials() {
        assert_eq!(pick_default(false, false), None);
        let (model, from) = pick_default(true, true).unwrap();
        assert!(model.starts_with("anthropic/") && from == "ANTHROPIC_API_KEY");
        let (model, from) = pick_default(false, true).unwrap();
        assert!(model.starts_with("chatgpt/") && from == "buu login chatgpt");
    }

    #[test]
    fn an_empty_answer_is_a_yes() {
        assert!(is_yes("\n") && is_yes(" Y\n") && is_yes("yes"));
        assert!(!is_yes("n\n") && !is_yes("no") && !is_yes("maybe"));
    }

    #[test]
    fn a_path_of_the_config_can_start_at_the_home_directory() {
        use clap::Parser as _;
        let cfg = Config {
            skills: vec!["~/skills".into(), "local".into()],
            mcp_servers: Some("~/mcp.json".into()),
            ..Config::default()
        };
        let home = std::path::Path::new("/h");
        let cli = Cli::parse_from(["buu", "--skills", "/flag"]);
        let (skills, mcp) = skills_and_mcp(&cli, &cfg, Some(home));
        assert_eq!(skills, ["/h/skills", "local", "/flag"].map(PathBuf::from));
        assert_eq!(mcp, Some(PathBuf::from("/h/mcp.json")));
        // The command line replaces the MCP file of the config.
        let cli = Cli::parse_from(["buu", "--mcp", "/flag.json"]);
        let (_, mcp) = skills_and_mcp(&cli, &cfg, Some(home));
        assert_eq!(mcp, Some(PathBuf::from("/flag.json")));
    }

    #[test]
    fn offline_without_the_sandbox_stops_the_start() {
        use clap::Parser as _;
        let cli = Cli::parse_from(["buu"]);
        let cfg = Config {
            sandbox_offline: true,
            ..Config::default()
        };
        // Without the sandbox the shell keeps the network, so the key alone is a mistake.
        assert_eq!(extensions(&cli, &cfg).err(), Some(exit::SETUP));
    }

    #[test]
    fn offline_sandbox_removes_both_web_tools() {
        let mut cfg = Config::default();
        assert_eq!(tools_for(&cfg), None);
        cfg.sandbox_offline = true;
        assert_eq!(
            tools_for(&cfg),
            Some(
                ["read", "write", "edit", "shell"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        cfg.builtin_tools = Some(
            ["read", "web_fetch", "web_search"]
                .map(str::to_owned)
                .to_vec(),
        );
        assert_eq!(tools_for(&cfg), Some(vec!["read".to_owned()]));
    }

    /// A config file and an agents directory in `dir`.
    fn files(dir: &std::path::Path) -> Cli {
        std::fs::create_dir_all(dir.join("agents")).unwrap();
        std::fs::write(
            dir.join("config.toml"),
            "model = \"file/m\"\nmodel_effort = \"low\"\nsidebar = false\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("agents/p.toml"),
            "description = \"Plans\"\nmodel_effort = \"high\"\nmodel = \"profile/m\"\n",
        )
        .unwrap();
        let file = dir.join("config.toml");
        Cli::try_parse_checked(["buu", "--config", file.to_str().unwrap()]).unwrap()
    }

    fn row<'a>(l: &'a service::Loaded, key: &str) -> &'a buu_config::settings::Setting {
        l.info.settings.iter().find(|s| s.key == key).unwrap()
    }

    #[test]
    fn a_profile_goes_over_the_file_and_no_profile_is_the_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let cli = files(dir.path());
        let agents = dir.path().join("agents");
        let with = load_agent(&cli, Some("p"), Some(&agents), &Approval::Deny).unwrap();
        assert_eq!(with.opts.effort.as_deref(), Some("high"));
        assert_eq!(with.opts.model.as_deref(), Some("profile/m"));
        assert_eq!(with.info.description.as_deref(), Some("Plans"));
        assert_eq!(with.info.name.as_deref(), Some("p"));
        assert!(!with.info.sidebar);
        assert_eq!(
            row(&with, "model_effort").source,
            buu_config::settings::Source::Profile("p".into())
        );
        let none = load_agent(&cli, None, Some(&agents), &Approval::Deny).unwrap();
        assert_eq!(none.opts.effort.as_deref(), Some("low"));
        assert_eq!(none.opts.model.as_deref(), Some("file/m"));
        assert_eq!(none.info.name, None);
    }

    #[test]
    fn a_command_line_option_beats_the_profile() {
        let dir = tempfile::tempdir().unwrap();
        let mut cli = files(dir.path());
        cli.model = Some("cli/m".into());
        cli.yolo = true;
        let agents = dir.path().join("agents");
        let l = load_agent(&cli, Some("p"), Some(&agents), &Approval::Deny).unwrap();
        assert_eq!(l.opts.model.as_deref(), Some("cli/m"));
        assert!(matches!(l.opts.approval, Approval::Off));
        assert_eq!(row(&l, "model").value, "cli/m");
    }

    #[test]
    fn a_missing_profile_names_the_ones_that_exist() {
        let dir = tempfile::tempdir().unwrap();
        let cli = files(dir.path());
        let agents = dir.path().join("agents");
        let Err(err) = load_agent(&cli, Some("nope"), Some(&agents), &Approval::Deny) else {
            panic!("a profile that does not exist loaded");
        };
        assert!(err.contains("nope") && err.contains("profiles: p"), "{err}");
    }
}
