//! The keys of `config.toml` as a table: where each value comes from, which keys the
//! user can change in a session, and how a change is saved to the file.

use std::fmt::Write as _;
use std::path::Path;

use serde::Serialize;

use crate::config::Config;

/// Where the value of a key comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Source {
    Default,
    File,
    Profile(String),
    /// A command-line option or an environment variable, such as `--model`.
    Flag(String),
}

impl Source {
    /// The words that a view shows.
    pub fn label(&self) -> String {
        match self {
            Self::Default => "default".to_owned(),
            Self::File => "config file".to_owned(),
            Self::Profile(_) => "profile".to_owned(),
            Self::Flag(flag) => flag.clone(),
        }
    }
}

/// What the user can enter for a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Kind {
    Bool,
    OneOf(&'static [&'static str]),
    Text,
}

/// The levels of `ponytail`, the mode that asks for the smallest complete change.
pub const PONYTAIL: &[&str] = &["off", "lite", "full", "ultra"];

/// The levels of `model_effort`.
pub const EFFORTS: &[&str] = &[
    "auto", "off", "minimal", "low", "medium", "high", "xhigh", "max",
];

/// One row of the view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Setting {
    pub key: &'static str,
    pub group: &'static str,
    /// The value as text. A list is joined with a comma and a space.
    pub value: String,
    pub source: Source,
    /// `None` for a key that the user cannot change here.
    pub kind: Option<Kind>,
}

struct Key {
    name: &'static str,
    group: &'static str,
    kind: Option<Kind>,
    default: &'static str,
}

const fn key(
    name: &'static str,
    group: &'static str,
    kind: Option<Kind>,
    default: &'static str,
) -> Key {
    Key {
        name,
        group,
        kind,
        default,
    }
}

/// Each key of `Config`, in the order of the view.
const KEYS: &[Key] = &[
    key("model", "model", Some(Kind::Text), ""),
    key("model_effort", "model", Some(Kind::OneOf(EFFORTS)), "auto"),
    key("theme", "interface", Some(Kind::Text), "default"),
    key("sidebar", "interface", Some(Kind::Bool), "true"),
    key("banner", "interface", Some(Kind::Bool), "true"),
    key("terminal", "interface", Some(Kind::Bool), "true"),
    key("terminal_key", "interface", Some(Kind::Text), "ctrl-t"),
    key("ponytail", "interface", Some(Kind::OneOf(PONYTAIL)), "off"),
    key("subagent", "tools", Some(Kind::Bool), "true"),
    key("monty", "tools", Some(Kind::Bool), "true"),
    key("todos", "tools", Some(Kind::Bool), "true"),
    key("approval", "view only", None, "ask"),
    key("syntax", "view only", None, "true"),
    key(
        "builtin_tools",
        "view only",
        None,
        "read, write, edit, shell, web_fetch, web_search",
    ),
    key("sandbox", "view only", None, "false"),
    key("sandbox_offline", "view only", None, "false"),
    key("sandbox_rw", "view only", None, ""),
    key("protect", "view only", None, ""),
    key("policy", "view only", None, ""),
    key("mcp_servers", "view only", None, ""),
    key("skills", "view only", None, ""),
    key("instructions", "view only", None, ""),
    key("description", "view only", None, ""),
    key("lsp", "view only", None, ""),
];

fn text(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => s.clone(),
        toml::Value::Table(t) => t.keys().cloned().collect::<Vec<_>>().join(", "),
        toml::Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

/// One row for each key of `Config`. For each key the first source that has it
/// counts: `flags` (key, value, option or variable), then the profile, then the file,
/// then the default.
pub fn describe(
    file: Option<&toml::Table>,
    profile: Option<(&str, &toml::Table)>,
    flags: &[(&str, String, String)],
) -> Vec<Setting> {
    KEYS.iter()
        .map(|k| {
            let from_flag = flags.iter().find(|(name, ..)| *name == k.name);
            let (value, source) = if let Some((_, value, label)) = from_flag {
                (value.clone(), Source::Flag(label.clone()))
            } else if let Some((name, value)) =
                profile.and_then(|(n, t)| t.get(k.name).map(|v| (n, v)))
            {
                (text(value), Source::Profile(name.to_owned()))
            } else if let Some(value) = file.and_then(|t| t.get(k.name)) {
                (text(value), Source::File)
            } else {
                (k.default.to_owned(), Source::Default)
            };
            Setting {
                key: k.name,
                group: k.group,
                value,
                source,
                kind: k.kind,
            }
        })
        .collect()
}

/// The names of the keys that the user can change.
pub fn changeable() -> Vec<&'static str> {
    KEYS.iter()
        .filter(|k| k.kind.is_some())
        .map(|k| k.name)
        .collect()
}

/// Checks `value` against the kind of `key` and gives it in its saved form.
///
/// # Errors
///
/// Returns a message for the notice when the key is unknown or view only, or when
/// the value does not fit the key.
pub fn check(key: &str, value: &str) -> Result<toml_edit::Value, String> {
    let Some(k) = KEYS.iter().find(|k| k.name == key) else {
        return Err(format!(
            "unknown key: {key} (keys: {})",
            changeable().join(", ")
        ));
    };
    let Some(kind) = k.kind else {
        return Err(format!(
            "{key} is view only here: edit the configuration file"
        ));
    };
    let value = value.trim();
    match kind {
        Kind::Bool => match value {
            "true" | "on" => Ok(true.into()),
            "false" | "off" => Ok(false.into()),
            _ => Err(format!(
                "{key} cannot be \"{value}\" (values: true, false, on, off)"
            )),
        },
        Kind::OneOf(allowed) if allowed.contains(&value) => Ok(value.into()),
        Kind::OneOf(allowed) => Err(format!(
            "{key} cannot be \"{value}\" (values: {})",
            allowed.join(", ")
        )),
        Kind::Text if value.is_empty() => Err(format!("{key} needs a value")),
        Kind::Text => Ok(value.into()),
    }
}

/// Writes `key` to the file at `path`. The other lines stay as they are, and a file
/// or a directory that does not exist is created.
///
/// # Errors
///
/// Returns a message when the key or value is not allowed, when the file cannot be
/// read, parsed or written, or when the result is not a valid configuration. The file
/// does not change then.
pub fn save(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let new = check(key, value)?;
    // A symbolic link keeps being a link: write to the file that it points to.
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let old = match std::fs::read_to_string(&target) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", target.display())),
    };
    let mut doc = old
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("{}: {e}", target.display()))?;
    let no_keys = doc.is_empty();
    match doc.get_mut(key).and_then(toml_edit::Item::as_value_mut) {
        Some(slot) => {
            // Keep the comment on the line of the key.
            let decor = slot.decor().clone();
            *slot = new;
            *slot.decor_mut() = decor;
        }
        None if no_keys => {
            // `toml_edit` would put the key before the comments of a file with no key.
            let mut text = old.clone();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            let _ = writeln!(text, "{key} = {new}");
            doc = text
                .parse()
                .map_err(|e| format!("{}: {e}", target.display()))?;
        }
        None => doc[key] = toml_edit::Item::Value(new),
    }
    let text = doc.to_string();
    Config::parse(&text).map_err(|e| format!("{}: {e}", target.display()))?;

    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = target.file_name().map_or_else(
        || "config.toml".into(),
        |n| n.to_string_lossy().into_owned(),
    );
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&temp, text).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("{}: {e}", target.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> toml::Table {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn every_field_of_config_has_a_row() {
        // This fails to compile when a field is added, so the table cannot fall behind.
        let Config {
            model: _,
            model_effort: _,
            mcp_servers: _,
            skills: _,
            approval: _,
            instructions: _,
            protect: _,
            sandbox: _,
            sandbox_rw: _,
            sandbox_offline: _,
            policy: _,
            subagent: _,
            monty: _,
            todos: _,
            syntax: _,
            theme: _,
            sidebar: _,
            banner: _,
            terminal: _,
            terminal_key: _,
            ponytail: _,
            builtin_tools: _,
            description: _,
            lsp: _,
        } = Config::default();
        assert_eq!(KEYS.len(), 24);
        // Each key is a field: Config rejects an unknown one.
        for k in KEYS {
            let line = format!("{} = {}\n", k.name, sample(k));
            Config::parse(&line).unwrap_or_else(|e| panic!("{}: {e}", k.name));
        }
    }

    fn sample(k: &Key) -> &'static str {
        match k.name {
            "skills" | "sandbox_rw" | "protect" | "builtin_tools" => "[]",
            "lsp" => "{}",
            "ponytail" => "\"full\"",
            "sandbox" | "sandbox_offline" | "sidebar" | "banner" | "terminal" | "subagent"
            | "monty" | "todos" | "syntax" => "true",
            _ => "\"x\"",
        }
    }

    #[test]
    fn ponytail_takes_a_level_and_nothing_else() {
        assert!(check("ponytail", "ultra").is_ok());
        assert!(check("ponytail", "review").is_err());
        assert!(check("ponytail", "true").is_err());
    }

    #[test]
    fn describe_orders_the_sources() {
        let file = table("model_effort = \"high\"\ntheme = \"tokyo-night\"\ntodos = false\n");
        let profile = table("model_effort = \"low\"\nprotect = [\".env\", \".git\"]\n");
        let flags = [("model", "a/b".to_owned(), "--model".to_owned())];
        let rows = describe(Some(&file), Some(("planner", &profile)), &flags);
        let row = |k: &str| rows.iter().find(|r| r.key == k).unwrap();
        assert_eq!(row("model").source, Source::Flag("--model".into()));
        assert_eq!(row("model").value, "a/b");
        assert_eq!(
            row("model_effort").source,
            Source::Profile("planner".into())
        );
        assert_eq!(row("model_effort").value, "low");
        assert_eq!(row("theme").source, Source::File);
        assert_eq!(row("todos").value, "false");
        assert_eq!(row("sidebar").source, Source::Default);
        assert_eq!(row("protect").value, ".env, .git");
        assert!(row("protect").kind.is_none());
        assert_eq!(rows.len(), 24);
    }

    #[test]
    fn save_changes_one_line_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let before =
            "# my settings\n\nmodel = \"a/b\" # the model\nmodel_effort = \"low\"\n\n[x]\n";
        std::fs::write(&path, before.replace("\n\n[x]\n", "\n")).unwrap();
        save(&path, "model_effort", "high").unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            after,
            "# my settings\n\nmodel = \"a/b\" # the model\nmodel_effort = \"high\"\n"
        );
        save(&path, "model", "c/d").unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("model = \"c/d\" # the model"), "{after}");
    }

    #[test]
    fn save_adds_a_key_and_creates_the_file_and_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new").join("config.toml");
        save(&path, "sidebar", "off").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "sidebar = false\n");
        save(&path, "todos", "true").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "sidebar = false\ntodos = true\n"
        );
    }

    #[test]
    fn save_rejects_bad_input_and_leaves_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "model_effort = \"low\"\n").unwrap();
        for (k, v) in [
            ("speed", "1"),
            ("model_effort", "fast"),
            ("sidebar", "maybe"),
            ("protect", ".env"),
            ("model", " "),
        ] {
            assert!(save(&path, k, v).is_err(), "{k} {v}");
        }
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "model_effort = \"low\"\n"
        );
        let err = check("protect", ".env").unwrap_err();
        assert!(err.contains("view only"), "{err}");
        let err = check("speed", "1").unwrap_err();
        assert!(err.contains("model, model_effort"), "{err}");
    }

    #[test]
    fn save_on_a_broken_file_returns_the_error_and_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "model_model_effort = [broken\n").unwrap();
        let err = save(&path, "sidebar", "off").unwrap_err();
        assert!(err.contains("config.toml"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "model_model_effort = [broken\n"
        );
        // A key that Config does not know makes the result invalid too.
        std::fs::write(&path, "flavor = \"x\"\n").unwrap();
        assert!(save(&path, "sidebar", "off").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "flavor = \"x\"\n");
    }

    #[cfg(unix)]
    #[test]
    fn save_through_a_link_changes_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.toml");
        let link = dir.path().join("config.toml");
        std::fs::write(&real, "model_effort = \"low\"\n").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        save(&link, "model_effort", "max").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(
            std::fs::read_to_string(&real).unwrap(),
            "model_effort = \"max\"\n"
        );
    }
}
