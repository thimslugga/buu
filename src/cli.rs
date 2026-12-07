//! Command-line arguments.

use std::path::PathBuf;

use clap::Parser;

/// A small terminal coding agent on the Strands Rust harness.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is one command-line flag"
)]
#[derive(Debug, Parser)]
#[command(name = "buu", version, about)]
pub struct Cli {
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

    /// ACP mode: serve the Agent Client Protocol over stdin and stdout, for editors.
    #[arg(long, conflicts_with_all = ["print", "json", "rpc", "continue_last", "resume", "prompt"])]
    pub acp: bool,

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
    #[arg(long)]
    pub no_session: bool,

    /// Model, as `provider/name`.
    #[arg(short, long, env = "BUU_MODEL")]
    pub model: Option<String>,

    /// Reasoning effort of the model. The default is `auto`: the level the model's vendor uses.
    #[arg(
        long,
        env = "BUU_EFFORT",
        value_name = "LEVEL",
        value_parser = ["auto", "off", "minimal", "low", "medium", "high", "xhigh", "max"]
    )]
    pub effort: Option<String>,

    /// Run tools without asking. Required for shell and edits in print and JSON modes.
    #[arg(long)]
    pub yolo: bool,

    /// Run shell commands in bubblewrap (read-only except the project directory).
    #[arg(long)]
    pub sandbox: bool,

    /// JSON file listing MCP servers.
    #[arg(long, value_name = "FILE")]
    pub mcp: Option<PathBuf>,

    /// Cedar policy file: every tool call must be permitted by it
    #[arg(long, value_name = "FILE")]
    pub policy: Option<PathBuf>,

    /// Extra skills directory (repeatable).
    #[arg(long = "skills", value_name = "DIR")]
    pub skills: Vec<PathBuf>,

    /// Directory of command-line tool definitions (`*.toml`). Repeat to add more directories.
    #[arg(long = "tools", value_name = "DIR")]
    pub tools: Vec<PathBuf>,

    /// Config file (default: ~/.config/buu/config.toml).
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,

    /// Agent profile: ~/.config/buu/agents/NAME.toml, laid over the config file.
    #[arg(long, env = "BUU_AGENT", value_name = "NAME")]
    pub agent: Option<String>,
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
    /// The prompt as one string.
    pub fn prompt_text(&self) -> String {
        self.prompt.join(" ")
    }

    /// Picks the front end. `stdin_is_tty` is passed in so this stays testable.
    pub fn mode(&self, stdin_is_tty: bool) -> Mode {
        if self.acp {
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
        Cli::try_parse_from(std::iter::once("buu").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn mode_selection() {
        assert_eq!(parse(&[]).mode(true), Mode::Interactive);
        assert_eq!(parse(&["hi"]).mode(true), Mode::Interactive);
        assert_eq!(parse(&["-p", "hi"]).mode(true), Mode::Print);
        assert_eq!(parse(&[]).mode(false), Mode::Print);
        assert_eq!(parse(&["--json", "hi"]).mode(true), Mode::Json);
        assert_eq!(parse(&["--rpc"]).mode(true), Mode::Rpc);
        assert_eq!(parse(&["--acp"]).mode(false), Mode::Acp);
    }

    #[test]
    fn an_agent_profile_is_named_in_every_mode() {
        assert_eq!(parse(&[]).agent, None);
        assert_eq!(
            parse(&["--agent", "planner"]).agent.as_deref(),
            Some("planner")
        );
        assert_eq!(
            parse(&["--acp", "--agent", "planner"]).mode(false),
            Mode::Acp
        );
    }

    #[test]
    fn conflicting_flags_rejected() {
        assert!(Cli::try_parse_from(["buu", "--json", "--rpc"]).is_err());
        assert!(Cli::try_parse_from(["buu", "-c", "--resume", "x"]).is_err());
        assert!(Cli::try_parse_from(["buu", "--acp", "--rpc"]).is_err());
        assert!(Cli::try_parse_from(["buu", "--acp", "hi"]).is_err());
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
        assert_eq!(parse(&[]).effort, None);
        assert_eq!(
            parse(&["--effort", "xhigh"]).effort.as_deref(),
            Some("xhigh")
        );
        assert!(Cli::try_parse_from(["buu", "--effort", "bogus"]).is_err());
    }

    #[test]
    fn prompt_joins_words() {
        assert_eq!(parse(&["fix", "the", "bug"]).prompt_text(), "fix the bug");
    }
}
