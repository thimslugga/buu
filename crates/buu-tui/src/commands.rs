//! Slash-command parsing and prompt templates.
//!
//! A line starting with `/` is a command. Unknown names are looked up as prompt
//! templates, in `.agent/commands/<name>.md` of the project and then in
//! `~/.config/buu/prompts/<name>.md`. A template can start with front matter that
//! describes it.

use std::path::PathBuf;

use buu_agent::ponytail::Level;

use crate::text::clip;

/// Where a command comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandSource {
    BuiltIn,
    /// `.agent/commands` of the working directory.
    Project,
    /// `~/.config/buu/prompts`.
    User,
}

/// A command, for `/help` and for the completion popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInfo {
    pub name: String,
    pub hint: String,
    pub description: String,
    pub source: CommandSource,
}

/// What `/goal` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalAction {
    /// Show the goal, the turn count and the last reason.
    Show,
    Clear,
    Set(String),
}

/// What `/ponytail` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PonytailAction {
    /// Show the status when the mode is on, and turn it on when it is off.
    Bare,
    Status,
    /// Set the level of the session.
    Set(Level),
    /// Save the level for new sessions.
    Default(Level),
    /// The word is not a level. Holds the word.
    Invalid(String),
}

/// The directories that hold command files, the first with the highest priority.
pub type CommandDirs = [(CommandSource, PathBuf)];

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
    /// Show the terminal panel.
    Terminal,
    /// A side question: one answer from the model, outside the conversation.
    Aside(String),
    /// Set, show or remove the goal.
    Goal(GoalAction),
    /// Write the conversation to a Markdown file. `None` is the default name.
    Export(Option<String>),
    /// Open the list of agent profiles, or switch to one. `off` is no profile.
    Agent(Option<String>),
    /// Open the configuration list, show one key, or change one key.
    Config {
        key: Option<String>,
        value: Option<String>,
    },
    /// Show or change the ponytail mode.
    Ponytail(PonytailAction),
    /// Open the list of reasoning efforts, or set one.
    Effort(Option<String>),
    /// Show a message and do nothing else.
    Message(String),
}

/// The built-in commands: name, hint and description. `/help` and the popup read it.
const BUILTIN: &[(&str, &str, &str)] = &[
    (
        "models",
        "",
        "list the models and select one (keeps the session)",
    ),
    ("model", "<provider/name>", "switch to a model by its name"),
    ("new", "", "start a new session"),
    ("fork", "", "branch this session and continue on the copy"),
    ("resume", "<id>", "switch to a saved session"),
    ("sessions", "", "list saved sessions"),
    ("terminal", "", "show the terminal panel"),
    (
        "btw",
        "<question>",
        "ask a side question, answered outside the conversation",
    ),
    (
        "goal",
        "[condition|clear]",
        "work until a condition is met, or show or remove the goal",
    ),
    (
        "effort",
        "[LEVEL]",
        "set the reasoning effort of the model, or list the levels",
    ),
    (
        "ponytail",
        "[lite|full|ultra|off|status|default LEVEL]",
        "ask for the smallest complete change, or show the level",
    ),
    (
        "export",
        "[path]",
        "write the conversation to a new Markdown file",
    ),
    (
        "compact",
        "",
        "summarize the older turns to free context, keep the recent ones",
    ),
    (
        "theme",
        "[name]",
        "set the colour theme, or list the themes",
    ),
    (
        "agent",
        "[name|off]",
        "list the agent profiles, or switch to one",
    ),
    (
        "config",
        "[key] [value]",
        "view the configuration, or change a key and save it",
    ),
    ("sidebar", "", "show or hide the sidebar"),
    ("help", "", "list the commands"),
    ("quit", "", "exit"),
];

/// Names that a file cannot take over: the built-in names and their short forms.
const RESERVED: &[&str] = &["exit", "q", "?"];

/// Longest description that a file without front matter gets from its first line.
const DESCRIPTION_W: usize = 60;

const TIPS: &str = "\
Esc or Ctrl-C cancels a run and clears queued messages.
Ctrl-O expands or collapses tool calls. PageUp and PageDown scroll, Ctrl-End jumps to the end.";

fn line(name: &str, hint: &str, description: &str) -> String {
    let head = if hint.is_empty() {
        format!("/{name}")
    } else {
        format!("/{name} {hint}")
    };
    format!("{head:<23} {description}")
}

/// The text of `/help`: the built-in commands, then the commands of each directory.
pub fn help(dirs: &CommandDirs) -> String {
    let mut out: Vec<String> = BUILTIN.iter().map(|(n, h, d)| line(n, h, d)).collect();
    out.push(line(
        "<name> [args]",
        "",
        "run a prompt template, listed below",
    ));
    for source in [CommandSource::Project, CommandSource::User] {
        let found: Vec<_> = list(dirs)
            .into_iter()
            .filter(|c| c.source == source)
            .collect();
        if found.is_empty() {
            continue;
        }
        out.push(match source {
            CommandSource::Project => "Project commands (.agent/commands):".to_owned(),
            _ => "User commands (~/.config/buu/prompts):".to_owned(),
        });
        out.extend(found.iter().map(|c| line(&c.name, &c.hint, &c.description)));
    }
    out.push(TIPS.to_owned());
    out.join("\n")
}

/// The commands: the built-in ones first, then the files of each directory in the order
/// of `dirs`, each group sorted by name. A name that an earlier source has is left out.
pub fn list(dirs: &CommandDirs) -> Vec<CommandInfo> {
    let mut out: Vec<CommandInfo> = BUILTIN
        .iter()
        .map(|(n, h, d)| CommandInfo {
            name: (*n).to_owned(),
            hint: (*h).to_owned(),
            description: (*d).to_owned(),
            source: CommandSource::BuiltIn,
        })
        .collect();
    for (source, dir) in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path
                .file_stem()
                .and_then(|n| n.to_str())
                .filter(|n| path.extension().is_some_and(|e| e == "md") && valid_name(n))
            else {
                continue;
            };
            if RESERVED.contains(&name) || out.iter().any(|c| c.name == name) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let (keys, body) = split_front_matter(&text);
            let key = |k: &str| {
                keys.iter()
                    .find(|(name, _)| *name == k)
                    .map(|(_, v)| (*v).to_owned())
            };
            found.push(CommandInfo {
                name: name.to_owned(),
                hint: key("argument-hint").unwrap_or_default(),
                description: key("description").unwrap_or_else(|| {
                    clip(
                        body.lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("")
                            .trim(),
                        DESCRIPTION_W,
                    )
                }),
                source: *source,
            });
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        out.extend(found);
    }
    out
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The `key: value` lines of the front matter of a file, and the text after it. Front
/// matter is a block between two `---` lines at the top. A block with no closing line is
/// not front matter, and the whole text comes back.
fn split_front_matter(text: &str) -> (Vec<(&str, &str)>, &str) {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (Vec::new(), text);
    };
    let mut keys = Vec::new();
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return (keys, &rest[at..]);
        }
        if let Some((k, v)) = line.split_once(':') {
            keys.push((k.trim(), v.trim()));
        }
    }
    (Vec::new(), text)
}

/// Parses one input line. `dirs` hold the command files.
pub fn parse(line: &str, dirs: &CommandDirs) -> Action {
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
        "btw" if args.is_empty() => Action::Message("usage: /btw <question>".into()),
        "btw" => Action::Aside(args.to_owned()),
        "terminal" => Action::Terminal,
        "goal" if args.is_empty() => Action::Goal(GoalAction::Show),
        "goal" if args == "clear" => Action::Goal(GoalAction::Clear),
        "goal" => Action::Goal(GoalAction::Set(args.to_owned())),
        "export" if args.is_empty() => Action::Export(None),
        "export" => Action::Export(Some(args.to_owned())),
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
        "ponytail" => Action::Ponytail(ponytail_action(args)),
        "effort" if args.is_empty() => Action::Effort(None),
        "effort" => Action::Effort(Some(args.to_owned())),
        "resume" if args.is_empty() => Action::Message("usage: /resume <id>".into()),
        "resume" => Action::Resume(args.to_owned()),
        _ => match load_template(dirs, name) {
            Some(tpl) => Action::Prompt(expand(&tpl, args)),
            None => Action::Message(format!("unknown command: /{name} (try /help)")),
        },
    }
}

fn ponytail_action(args: &str) -> PonytailAction {
    let mut words = args.split_whitespace();
    match (words.next(), words.next()) {
        (None, _) => PonytailAction::Bare,
        (Some(w), _) if w.eq_ignore_ascii_case("status") => PonytailAction::Status,
        (Some(w), level) if w.eq_ignore_ascii_case("default") => {
            let word = level.unwrap_or_default();
            Level::parse(word).map_or_else(
                || PonytailAction::Invalid(word.to_owned()),
                PonytailAction::Default,
            )
        }
        (Some(w), _) => Level::parse(w).map_or_else(
            || PonytailAction::Invalid(w.to_owned()),
            PonytailAction::Set,
        ),
    }
}

fn load_template(dirs: &CommandDirs, name: &str) -> Option<String> {
    // Template names are plain words; this blocks `/../x` style traversal.
    if !valid_name(name) {
        return None;
    }
    dirs.iter().find_map(|(_, dir)| {
        let text = std::fs::read_to_string(dir.join(format!("{name}.md"))).ok()?;
        Some(split_front_matter(&text).1.to_owned())
    })
}

/// Fills `$ARGUMENTS` and `$1`..`$9` in a template. The template is read one time, so a
/// `$1` in the arguments of the user stays as text.
pub fn expand(template: &str, args: &str) -> String {
    let words: Vec<&str> = args.split_whitespace().collect();
    let mut out = String::with_capacity(template.len() + args.len());
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        if let Some(after) = tail.strip_prefix("ARGUMENTS") {
            out.push_str(args);
            rest = after;
        } else if let Some(n) = tail.chars().next().and_then(|c| c.to_digit(10))
            && n > 0
        {
            let word = usize::try_from(n - 1).ok().and_then(|i| words.get(i));
            out.push_str(word.copied().unwrap_or(""));
            rest = &tail[1..];
        } else {
            out.push('$');
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn btw_takes_a_question() {
        assert_eq!(
            parse("/btw what is -m?", &[]),
            Action::Aside("what is -m?".into())
        );
        assert_eq!(
            parse("/btw", &[]),
            Action::Message("usage: /btw <question>".into())
        );
    }

    #[test]
    fn terminal_shows_the_panel() {
        assert_eq!(parse("/terminal", &[]), Action::Terminal);
    }

    #[test]
    fn there_is_no_note_command() {
        assert!(BUILTIN.iter().all(|(name, ..)| *name != "note"));
    }

    #[test]
    fn goal_shows_sets_or_clears() {
        assert_eq!(parse("/goal", &[]), Action::Goal(GoalAction::Show));
        assert_eq!(parse("/goal clear", &[]), Action::Goal(GoalAction::Clear));
        assert_eq!(
            parse("/goal all tests pass", &[]),
            Action::Goal(GoalAction::Set("all tests pass".into()))
        );
    }

    #[test]
    fn export_takes_an_optional_path() {
        assert_eq!(parse("/export", &[]), Action::Export(None));
        assert_eq!(
            parse("/export notes/run.md", &[]),
            Action::Export(Some("notes/run.md".into()))
        );
    }

    #[test]
    fn agent_takes_an_optional_name() {
        assert_eq!(parse("/agent", &[]), Action::Agent(None));
        assert_eq!(
            parse("/agent planner", &[]),
            Action::Agent(Some("planner".into()))
        );
        assert_eq!(parse("/agent off", &[]), Action::Agent(Some("off".into())));
    }

    #[test]
    fn config_takes_an_optional_key_and_value() {
        let cfg = |k: Option<&str>, v: Option<&str>| Action::Config {
            key: k.map(Into::into),
            value: v.map(Into::into),
        };
        assert_eq!(parse("/config", &[]), cfg(None, None));
        assert_eq!(
            parse("/config model_effort", &[]),
            cfg(Some("model_effort"), None)
        );
        assert_eq!(
            parse("/config model_effort high", &[]),
            cfg(Some("model_effort"), Some("high"))
        );
        assert_eq!(
            parse("/config model a/b c", &[]),
            cfg(Some("model"), Some("a/b c"))
        );
    }

    #[test]
    fn effort_forms() {
        assert_eq!(parse("/effort", &[]), Action::Effort(None));
        assert_eq!(
            parse("/effort xhigh", &[]),
            Action::Effort(Some("xhigh".into()))
        );
    }

    #[test]
    fn ponytail_forms() {
        use buu_agent::ponytail::Level;
        let p = |line| parse(line, &[]);
        assert_eq!(p("/ponytail"), Action::Ponytail(PonytailAction::Bare));
        assert_eq!(
            p("/ponytail status"),
            Action::Ponytail(PonytailAction::Status)
        );
        assert_eq!(
            p("/ponytail ULTRA"),
            Action::Ponytail(PonytailAction::Set(Level::Ultra))
        );
        assert_eq!(
            p("/ponytail lite extra words"),
            Action::Ponytail(PonytailAction::Set(Level::Lite))
        );
        assert_eq!(
            p("/ponytail default full"),
            Action::Ponytail(PonytailAction::Default(Level::Full))
        );
        for line in [
            "/ponytail review",
            "/ponytail default",
            "/ponytail default review",
        ] {
            assert!(
                matches!(p(line), Action::Ponytail(PonytailAction::Invalid(_))),
                "{line}"
            );
        }
    }

    #[test]
    fn plain_text_is_a_prompt() {
        assert_eq!(
            parse("fix the bug", &[]),
            Action::Prompt("fix the bug".into())
        );
    }

    #[test]
    fn builtin_commands() {
        assert_eq!(parse("/quit", &[]), Action::Quit);
        assert_eq!(parse("/compact", &[]), Action::Compact);
        assert_eq!(parse("/model a/b", &[]), Action::SwitchModel("a/b".into()));
        assert_eq!(
            parse("/resume abcd1234", &[]),
            Action::Resume("abcd1234".into())
        );
        assert_eq!(parse("/model", &[]), Action::Models);
        assert_eq!(parse("/models", &[]), Action::Models);
        assert!(matches!(parse("/nope", &[]), Action::Message(m) if m.contains("unknown")));
    }

    #[test]
    fn templates_expand() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("fix.md"), "Fix $1 in $2. All: $ARGUMENTS").unwrap();
        assert_eq!(
            parse(
                "/fix bug main.rs",
                &[(CommandSource::User, d.path().to_path_buf())]
            ),
            Action::Prompt("Fix bug in main.rs. All: bug main.rs".into())
        );
    }

    #[test]
    fn a_placeholder_in_the_arguments_is_text() {
        assert_eq!(
            expand("Review: $ARGUMENTS", "why does awk '{print $1}' fail"),
            "Review: why does awk '{print $1}' fail"
        );
        assert_eq!(expand("$2 then $1", "$1 b"), "b then $1");
        // A word that is missing is empty, and other `$` text stays.
        assert_eq!(expand("$1 costs $5 and $", "tea"), "tea costs  and $");
        assert_eq!(expand("$0 $x $ARG é$1", "a"), "$0 $x $ARG éa");
    }

    #[test]
    fn template_names_cannot_traverse() {
        let d = tempfile::tempdir().unwrap();
        assert!(matches!(
            parse(
                "/../etc/passwd",
                &[(CommandSource::User, d.path().to_path_buf())]
            ),
            Action::Message(_)
        ));
    }

    fn dirs(project: &std::path::Path, user: &std::path::Path) -> Vec<(CommandSource, PathBuf)> {
        vec![
            (CommandSource::Project, project.to_path_buf()),
            (CommandSource::User, user.to_path_buf()),
        ]
    }

    fn write(dir: &std::path::Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn a_project_file_replaces_a_user_file_with_the_same_name() {
        let (p, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(p.path(), "fix.md", "project $ARGUMENTS");
        write(u.path(), "fix.md", "user $ARGUMENTS");
        write(u.path(), "only-user.md", "mine");
        let d = dirs(p.path(), u.path());
        assert_eq!(parse("/fix x", &d), Action::Prompt("project x".into()));
        assert_eq!(parse("/only-user", &d), Action::Prompt("mine".into()));
        let fix: Vec<_> = list(&d).into_iter().filter(|c| c.name == "fix").collect();
        assert_eq!(fix.len(), 1);
        assert_eq!(fix[0].source, CommandSource::Project);
    }

    #[test]
    fn a_file_cannot_replace_a_built_in_command() {
        let (p, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(p.path(), "quit.md", "not a quit");
        write(p.path(), "exit.md", "not an exit");
        let d = dirs(p.path(), u.path());
        assert_eq!(parse("/quit", &d), Action::Quit);
        assert_eq!(parse("/exit", &d), Action::Quit);
        assert!(list(&d).iter().all(|c| c.source == CommandSource::BuiltIn));
    }

    #[test]
    fn front_matter_describes_the_command_and_is_not_part_of_the_prompt() {
        let (p, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(
            p.path(),
            "review.md",
            "---\ndescription: Review the staged changes\nargument-hint: [focus]\nmodel: other\n---\nLook at the diff. Focus on $ARGUMENTS.\n",
        );
        let d = dirs(p.path(), u.path());
        assert_eq!(
            parse("/review tests", &d),
            Action::Prompt("Look at the diff. Focus on tests.\n".into())
        );
        let info = list(&d).into_iter().find(|c| c.name == "review").unwrap();
        assert_eq!(info.description, "Review the staged changes");
        assert_eq!(info.hint, "[focus]");
    }

    #[test]
    fn an_open_block_is_a_template_and_the_first_line_is_the_description() {
        let (p, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(p.path(), "open.md", "---\ndescription: x\nbody\n");
        write(
            u.path(),
            "plain.md",
            "\nSummarize the last day of commits.\nMore.\n",
        );
        write(u.path(), "long.md", &"word ".repeat(40));
        let d = dirs(p.path(), u.path());
        assert_eq!(
            parse("/open", &d),
            Action::Prompt("---\ndescription: x\nbody\n".into())
        );
        let all = list(&d);
        let plain = all.iter().find(|c| c.name == "plain").unwrap();
        assert_eq!(plain.description, "Summarize the last day of commits.");
        let long = all.iter().find(|c| c.name == "long").unwrap();
        assert!(long.description.chars().count() <= 60 && long.description.ends_with('…'));
    }

    #[test]
    fn the_list_has_built_ins_first_then_each_directory_sorted() {
        let (p, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for n in ["b.md", "a.md"] {
            write(p.path(), n, "x");
        }
        write(u.path(), "c.md", "x");
        write(u.path(), "notes.txt", "x");
        let all = list(&dirs(p.path(), u.path()));
        let tail: Vec<_> = all
            .iter()
            .filter(|c| c.source != CommandSource::BuiltIn)
            .map(|c| (c.name.as_str(), c.source))
            .collect();
        assert_eq!(
            tail,
            [
                ("a", CommandSource::Project),
                ("b", CommandSource::Project),
                ("c", CommandSource::User)
            ]
        );
        assert_eq!(all[0].source, CommandSource::BuiltIn);
    }

    #[test]
    fn help_lists_the_built_ins_and_the_files_with_their_hints() {
        let (p, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(
            p.path(),
            "review.md",
            "---\ndescription: Review it\nargument-hint: [focus]\n---\nx",
        );
        write(u.path(), "standup.md", "Summarize the day");
        let text = help(&dirs(p.path(), u.path()));
        assert!(text.contains("/models "));
        assert!(text.contains("Project commands (.agent/commands):"));
        assert!(text.contains("/review [focus]") && text.contains("Review it"));
        assert!(text.contains("User commands (~/.config/buu/prompts):"));
        assert!(text.contains("/standup") && text.contains("Summarize the day"));
    }
}
