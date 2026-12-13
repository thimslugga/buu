//! Slash-command parsing and prompt templates.
//!
//! A line starting with `/` is a command. Unknown names are looked up as prompt
//! templates in `~/.config/buu/prompts/<name>.md`.

use std::path::Path;

/// What the front end should do with an input line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Send this text to the agent.
    Prompt(String),
    Quit,
    NewSession,
    Fork,
    Compact,
    SwitchModel(String),
    /// Open the list of models.
    Models,
    Resume(String),
    ListSessions,
    Help,
    /// Set the colour theme, or list the themes when no name is given.
    Theme(Option<String>),
    /// Show or hide the sidebar.
    Sidebar,
    /// Open the list of agent profiles, or switch to one. `off` is no profile.
    Agent(Option<String>),
    /// Open the configuration list, show one key, or change one key.
    Config {
        key: Option<String>,
        value: Option<String>,
    },
    /// Show a message and do nothing else.
    Message(String),
}

/// Help text for `/help`.
pub const HELP: &str = "\
/models                 list the models and select one (keeps the session)
/model <provider/name>  switch to a model by its name
/new                    start a new session
/fork                   branch this session and continue on the copy
/resume <id>            switch to a saved session
/sessions               list saved sessions
/compact                summarize the older turns to free context, keep the recent ones
/theme [name]           set the colour theme, or list the themes
/agent [name|off]       list the agent profiles, or switch to one
/config [key] [value]   view the configuration, or change a key and save it
/sidebar                show or hide the sidebar
/quit                   exit
/<name> [args]          run a prompt template from the prompts directory
Esc or Ctrl-C cancels a run and clears queued messages.
Ctrl-O expands or collapses tool calls. PageUp and PageDown scroll, Ctrl-End jumps to the end.";

/// Parses one input line. `prompts` is the template directory, if any.
pub fn parse(line: &str, prompts: Option<&Path>) -> Action {
    let line = line.trim();
    let Some(rest) = line.strip_prefix('/') else {
        return Action::Prompt(line.to_owned());
    };
    let (name, args) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(n, a)| (n, a.trim()));
    match name {
        "quit" | "exit" | "q" => Action::Quit,
        "new" => Action::NewSession,
        "fork" => Action::Fork,
        "help" | "?" => Action::Help,
        "sessions" => Action::ListSessions,
        "sidebar" => Action::Sidebar,
        "theme" if args.is_empty() => Action::Theme(None),
        "theme" => Action::Theme(Some(args.to_owned())),
        "compact" => Action::Compact,
        "models" => Action::Models,
        "model" if args.is_empty() => Action::Models,
        "model" => Action::SwitchModel(args.to_owned()),
        "agent" if args.is_empty() => Action::Agent(None),
        "agent" => Action::Agent(Some(args.to_owned())),
        "config" => {
            let (key, value) = args
                .split_once(char::is_whitespace)
                .map_or((args, ""), |(k, v)| (k, v.trim()));
            Action::Config {
                key: (!key.is_empty()).then(|| key.to_owned()),
                value: (!value.is_empty()).then(|| value.to_owned()),
            }
        }
        "resume" if args.is_empty() => Action::Message("usage: /resume <id>".into()),
        "resume" => Action::Resume(args.to_owned()),
        _ => match load_template(prompts, name) {
            Some(tpl) => Action::Prompt(expand(&tpl, args)),
            None => Action::Message(format!("unknown command: /{name} (try /help)")),
        },
    }
}

fn load_template(dir: Option<&Path>, name: &str) -> Option<String> {
    // Template names are plain words; this blocks `/../x` style traversal.
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    std::fs::read_to_string(dir?.join(format!("{name}.md"))).ok()
}

/// Fills `$ARGUMENTS` and `$1`..`$9` in a template.
pub fn expand(template: &str, args: &str) -> String {
    let words: Vec<&str> = args.split_whitespace().collect();
    let mut out = template.replace("$ARGUMENTS", args);
    for i in (1..=9).rev() {
        out = out.replace(&format!("${i}"), words.get(i - 1).copied().unwrap_or(""));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_takes_an_optional_name() {
        assert_eq!(parse("/agent", None), Action::Agent(None));
        assert_eq!(
            parse("/agent planner", None),
            Action::Agent(Some("planner".into()))
        );
        assert_eq!(parse("/agent off", None), Action::Agent(Some("off".into())));
    }

    #[test]
    fn config_takes_an_optional_key_and_value() {
        let cfg = |k: Option<&str>, v: Option<&str>| Action::Config {
            key: k.map(Into::into),
            value: v.map(Into::into),
        };
        assert_eq!(parse("/config", None), cfg(None, None));
        assert_eq!(
            parse("/config model_effort", None),
            cfg(Some("model_effort"), None)
        );
        assert_eq!(
            parse("/config model_effort high", None),
            cfg(Some("model_effort"), Some("high"))
        );
        assert_eq!(
            parse("/config model a/b c", None),
            cfg(Some("model"), Some("a/b c"))
        );
    }

    #[test]
    fn plain_text_is_a_prompt() {
        assert_eq!(
            parse("fix the bug", None),
            Action::Prompt("fix the bug".into())
        );
    }

    #[test]
    fn builtin_commands() {
        assert_eq!(parse("/quit", None), Action::Quit);
        assert_eq!(parse("/compact", None), Action::Compact);
        assert_eq!(parse("/model a/b", None), Action::SwitchModel("a/b".into()));
        assert_eq!(
            parse("/resume abcd1234", None),
            Action::Resume("abcd1234".into())
        );
        assert_eq!(parse("/model", None), Action::Models);
        assert_eq!(parse("/models", None), Action::Models);
        assert!(matches!(parse("/nope", None), Action::Message(m) if m.contains("unknown")));
    }

    #[test]
    fn templates_expand() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("fix.md"), "Fix $1 in $2. All: $ARGUMENTS").unwrap();
        assert_eq!(
            parse("/fix bug main.rs", Some(d.path())),
            Action::Prompt("Fix bug in main.rs. All: bug main.rs".into())
        );
    }

    #[test]
    fn template_names_cannot_traverse() {
        let d = tempfile::tempdir().unwrap();
        assert!(matches!(
            parse("/../etc/passwd", Some(d.path())),
            Action::Message(_)
        ));
    }
}
