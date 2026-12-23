//! Command-line arguments.

use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser, Subcommand};

/// A small terminal coding agent on the Strands Rust harness.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is one command-line flag"
)]
#[derive(Debug, Clone, Parser)]
#[command(name = "buu", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Sub>,

    /// Prompt. With no prompt on a terminal, starts the interactive UI.
    pub prompt: Vec<String>,

    /// Print mode: run the prompt, print the answer, exit.
    #[arg(short = 'p', long)]
    pub print: bool,

    /// JSON mode: run the prompt, print one event per line, exit.
    #[arg(long, conflicts_with = "rpc")]
    pub json: bool,

    /// RPC mode: JSON lines over stdin and stdout.
    #[arg(long)]
    pub rpc: bool,

    /// Continue the most recent session in this directory.
    #[arg(short = 'c', long = "continue", conflicts_with = "resume")]
    pub continue_last: bool,

    /// Resume a session by id.
    #[arg(long, value_name = "ID")]
    pub resume: Option<String>,

    /// List saved sessions and exit.
    #[arg(long)]
    pub list_sessions: bool,

    /// With --list-sessions: show forks nested under their parents.
    #[arg(long, requires = "list_sessions")]
    pub tree: bool,

    /// Do not save the session.
    #[arg(long, global = true)]
    pub ephemeral_session: bool,

    /// Model, as `provider/name`.
    #[arg(short, long, global = true, env = "BUU_HARNESS_MODEL")]
    pub model: Option<String>,

    /// Reasoning effort of the model. The default is `auto`: the level the model's vendor uses.
    #[arg(
        long,
        global = true,
        env = "BUU_HARNESS_MODEL_EFFORT_LEVEL",
        value_name = "LEVEL",
        value_parser = ["auto", "off", "minimal", "low", "medium", "high", "xhigh", "max"]
    )]
    pub model_effort: Option<String>,

    /// Run tools without asking. Required for shell and edits in print and JSON modes.
    #[arg(long, global = true)]
    pub yolo: bool,

    /// Run shell commands in bubblewrap (read-only except the project directory).
    #[arg(long, global = true)]
    pub sandbox: bool,

    /// JSON file listing MCP servers.
    #[arg(long, global = true, value_name = "FILE")]
    pub mcp: Option<PathBuf>,

    /// Policy file, Dogwood for `.dw` and Cedar for the rest: it must permit every tool call
    #[arg(long, global = true, value_name = "FILE")]
    pub policy: Option<PathBuf>,

    /// Extra skills directory (repeatable).
    #[arg(long = "skills", global = true, value_name = "DIR")]
    pub skills: Vec<PathBuf>,

    /// Directory of command-line tool definitions (`*.toml`). Repeat to add more directories.
    #[arg(long = "tools", global = true, value_name = "DIR")]
    pub tools: Vec<PathBuf>,

    /// Config file (default: ~/.config/buu/config.toml).
    #[arg(
        long,
        global = true,
        env = "BUU_HARNESS_CONFIG_FILE",
        value_name = "FILE"
    )]
    pub config: Option<PathBuf>,

    /// Agent profile: ~/.config/buu/agents/NAME.toml, laid over the config file.
    #[arg(long, global = true, env = "BUU_AGENT", value_name = "NAME")]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum Sub {
    /// ACP mode: serve the Agent Client Protocol over stdin and stdout, for editors.
    Acp,
    /// Sign in to a provider that uses an account, not an API key.
    Login {
        provider: AccountProvider,
        /// Sign in with a code that you enter on another device, not in a browser here.
        #[arg(long)]
        device: bool,
    },
    /// Remove the stored sign-in of a provider.
    Logout { provider: AccountProvider },
}

/// A provider that buu signs in to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum AccountProvider {
    /// The `ChatGPT` subscription, for `chatgpt/` models.
    Chatgpt,
}

/// Which front end to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Interactive,
    Print,
    Json,
    Rpc,
    Acp,
}

impl Cli {
    /// Parses the arguments. A subcommand cannot be used with another mode or a saved session.
    ///
    /// # Errors
    ///
    /// A usage error of `clap`, for arguments that it rejects or that a subcommand cannot have.
    pub fn try_parse_checked<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let cli = Self::try_parse_from(args)?;
        let other_mode =
            cli.print || cli.json || cli.rpc || cli.continue_last || cli.resume.is_some();
        if cli.command.is_some() && other_mode {
            return Err(Self::command().error(
                ErrorKind::ArgumentConflict,
                "a subcommand cannot be used with --print, --json, --rpc, --continue or --resume",
            ));
        }
        Ok(cli)
    }

    /// The prompt as one string.
    pub fn prompt_text(&self) -> String {
        self.prompt.join(" ")
    }

    /// Picks the front end. `stdin_is_tty` is passed in so this stays testable.
    pub fn mode(&self, stdin_is_tty: bool) -> Mode {
        if self.command == Some(Sub::Acp) {
            Mode::Acp
        } else if self.rpc {
            Mode::Rpc
        } else if self.json {
            Mode::Json
        } else if self.print || (self.prompt.is_empty() && !stdin_is_tty) {
            Mode::Print
        } else {
            Mode::Interactive
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_checked(std::iter::once("buu").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn login_and_logout_take_a_provider() {
        let chatgpt = AccountProvider::Chatgpt;
        assert_eq!(
            parse(&["login", "chatgpt"]).command,
            Some(Sub::Login {
                provider: chatgpt,
                device: false
            })
        );
        assert_eq!(
            parse(&["login", "chatgpt", "--device"]).command,
            Some(Sub::Login {
                provider: chatgpt,
                device: true
            })
        );
        assert_eq!(
            parse(&["logout", "chatgpt"]).command,
            Some(Sub::Logout { provider: chatgpt })
        );
        let args = |rest: &[&str]| {
            Cli::try_parse_checked(std::iter::once("buu").chain(rest.iter().copied())).is_err()
        };
        assert!(args(&["login"]) && args(&["login", "other"]));
        assert!(args(&["login", "chatgpt", "--print"]));
    }

    #[test]
    fn mode_selection() {
        assert_eq!(parse(&[]).mode(true), Mode::Interactive);
        assert_eq!(parse(&["hi"]).mode(true), Mode::Interactive);
        assert_eq!(parse(&["-p", "hi"]).mode(true), Mode::Print);
        assert_eq!(parse(&[]).mode(false), Mode::Print);
        assert_eq!(parse(&["--json", "hi"]).mode(true), Mode::Json);
        assert_eq!(parse(&["--rpc"]).mode(true), Mode::Rpc);
        assert_eq!(parse(&["acp"]).mode(false), Mode::Acp);
    }

    #[test]
    fn an_agent_profile_is_named_in_every_mode() {
        assert_eq!(parse(&[]).agent, None);
        assert_eq!(
            parse(&["--agent", "planner"]).agent.as_deref(),
            Some("planner")
        );
        assert_eq!(parse(&["acp", "--agent", "planner"]).mode(false), Mode::Acp);
        let cli = parse(&["--agent", "planner", "acp"]);
        assert_eq!(cli.mode(false), Mode::Acp);
        assert_eq!(cli.agent.as_deref(), Some("planner"));
    }

    #[test]
    fn conflicting_flags_rejected() {
        assert!(Cli::try_parse_from(["buu", "--json", "--rpc"]).is_err());
        assert!(Cli::try_parse_from(["buu", "-c", "--resume", "x"]).is_err());
        assert!(Cli::try_parse_checked(["buu", "--rpc", "acp"]).is_err());
        assert!(Cli::try_parse_checked(["buu", "acp", "--rpc"]).is_err());
        assert!(Cli::try_parse_checked(["buu", "acp", "hi"]).is_err());
        assert!(Cli::try_parse_checked(["buu", "--resume", "x", "acp"]).is_err());
        assert!(Cli::try_parse_checked(["buu", "--acp"]).is_err());
    }

    #[test]
    fn flags_after_the_prompt_are_still_flags() {
        // The README shows `buu -p "summarise this repo" --yolo`. The flag must not
        // be swallowed into the prompt text.
        let cli = parse(&["-p", "summarise this repo", "--yolo"]);
        assert!(cli.yolo, "--yolo after the prompt was read as prompt text");
        assert_eq!(cli.prompt_text(), "summarise this repo");

        let cli = parse(&["fix", "the", "bug", "--json", "--model", "anthropic/x"]);
        assert!(cli.json);
        assert_eq!(cli.model.as_deref(), Some("anthropic/x"));
        assert_eq!(cli.prompt_text(), "fix the bug");
    }

    #[test]
    fn effort_takes_a_known_level_only() {
        assert_eq!(parse(&[]).model_effort, None);
        assert_eq!(
            parse(&["--model-effort", "xhigh"]).model_effort.as_deref(),
            Some("xhigh")
        );
        assert!(Cli::try_parse_from(["buu", "--model-effort", "bogus"]).is_err());
    }

    #[test]
    fn the_word_acp_inside_a_prompt_is_prompt_text() {
        let cli = parse(&["explain", "acp"]);
        assert_eq!(cli.command, None);
        assert_eq!(cli.prompt_text(), "explain acp");
        assert_eq!(parse(&["-p", "acp is what"]).command, None);
    }

    #[test]
    fn prompt_joins_words() {
        assert_eq!(parse(&["fix", "the", "bug"]).prompt_text(), "fix the bug");
    }
}
