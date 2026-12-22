//! User configuration (`~/.config/buu/config.toml`) and XDG paths.
//!
//! Secrets never live here. Provider keys come from the environment.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// A language server that buu starts: `[lsp.NAME]` in the config file.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LspServer {
    /// The program to start.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// The language id that the server expects in `textDocument/didOpen`.
    pub language: String,
    /// File extensions, without the dot, that the server handles.
    pub extensions: Vec<String>,
}

impl LspServer {
    /// True when the server handles the file at `path`.
    pub fn handles(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions.iter().any(|x| x == e))
    }
}

/// Contents of `config.toml`. Every field is optional.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `provider/name` model string.
    pub model: Option<String>,
    /// Reasoning effort of the model: `auto` (default), `off`, `minimal`, `low`,
    /// `medium`, `high`, `xhigh` or `max`.
    pub model_effort: Option<String>,
    /// JSON file listing MCP servers.
    pub mcp_servers: Option<PathBuf>,
    /// Extra skill directories.
    pub skills: Vec<PathBuf>,
    /// Approval policy: `ask` (default) or `off`.
    pub approval: Option<String>,
    /// Extra text appended to the system prompt.
    pub instructions: Option<String>,
    /// Paths or names the agent may not read, write or edit (for example `.env`, `~/.ssh`).
    pub protect: Vec<String>,
    /// Run `shell` commands in bubblewrap: read-only filesystem except the project.
    pub sandbox: bool,
    /// Extra writable paths inside the sandbox (for example `~/.cargo`).
    pub sandbox_rw: Vec<PathBuf>,
    /// Cut the network inside the sandbox (no downloads, no `cargo fetch`).
    pub sandbox_offline: bool,
    /// Cedar policy file. Every tool call must be permitted by it.
    pub policy: Option<PathBuf>,
    /// Offer the `subagent` tool. On by default.
    pub subagent: Option<bool>,
    /// Offer the `programmatic_tool_caller` tool, which runs Python in the Monty
    /// interpreter. On by default.
    pub monty: Option<bool>,
    /// Offer the `todo_write` tool, with which the model keeps a task list. On by default.
    pub todos: Option<bool>,
    /// Colour theme of the interactive UI. `/theme` lists the names.
    pub theme: Option<String>,
    /// Offer `outline`, `find_symbol` and `get_symbol`, and add the syntax errors of a file
    /// to the result of `write` and `edit`. On by default.
    pub syntax: Option<bool>,
    /// Show the sidebar in the interactive UI. On by default.
    pub sidebar: Option<bool>,
    /// Start a new session of the interactive UI with a banner. On by default.
    pub banner: Option<bool>,
    /// Offer the terminal panel of the interactive UI. On by default.
    pub terminal: Option<bool>,
    /// The key that shows and hides the terminal panel, such as `ctrl-t` (default),
    /// `alt-t` or `f12`.
    pub terminal_key: Option<String>,
    /// The ponytail level for a new session: `off` (default), `lite`, `full` or `ultra`.
    #[serde(deserialize_with = "ponytail_level")]
    pub ponytail: Option<String>,
    /// Which of `read`, `write`, `edit` and `shell` the model gets. All four by default.
    pub builtin_tools: Option<Vec<String>>,
    /// What an agent profile is for. Shown when the profile starts.
    pub description: Option<String>,
    /// Language servers, by name. After a `write` or `edit`, buu adds their diagnostics
    /// to the tool result.
    pub lsp: std::collections::BTreeMap<String, LspServer>,
}

/// Reads the `ponytail` key and rejects a value that is not a level.
fn ponytail_level<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(d)?;
    match value.as_deref() {
        Some(v) if !crate::settings::PONYTAIL.contains(&v) => {
            Err(serde::de::Error::custom(format!(
                "ponytail must be one of {}",
                crate::settings::PONYTAIL.join(", ")
            )))
        }
        _ => Ok(value),
    }
}

impl Config {
    /// Parses TOML text.
    ///
    /// # Errors
    ///
    /// Returns the TOML error when `text` does not parse or does not match the
    /// config fields.
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    /// Loads the file at `path`. A missing file gives the default config.
    ///
    /// # Errors
    ///
    /// Returns a message that names `path` when the file exists but cannot be
    /// read or does not parse.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Loads the config file at `path`, when one is given, and lays the agent
    /// profile `name` from the directory `agents` over it. A key in the profile
    /// replaces the same key of the config file.
    ///
    /// # Errors
    ///
    /// Returns a message that names the file when the config or the profile
    /// cannot be read or does not parse. A profile that does not exist is an
    /// error too, and the message lists the ones that do.
    pub fn load_with_agent(
        path: Option<&Path>,
        agents: Option<&Path>,
        name: Option<&str>,
    ) -> Result<Self, String> {
        let Some(name) = name else {
            return path.map_or_else(|| Ok(Self::default()), Self::load);
        };
        let plain = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        let Some(agents) = agents.filter(|_| plain) else {
            return Err(format!(
                "\"{name}\" is not an agent profile name: use letters, digits, - and _"
            ));
        };
        let file = agents.join(format!("{name}.toml"));
        let Some(profile) = read_table(&file)? else {
            let known = agent_names(agents);
            let known = if known.is_empty() {
                "there are none".to_owned()
            } else {
                format!("profiles: {}", known.join(", "))
            };
            return Err(format!(
                "no agent profile \"{name}\" in {} ({known})",
                agents.display()
            ));
        };
        let mut merged = match path {
            Some(path) => read_table(path)?.unwrap_or_default(),
            None => toml::Table::new(),
        };
        merged.extend(profile);
        merged
            .try_into()
            .map_err(|e| format!("{}: {e}", file.display()))
    }
}

/// The TOML table in the file at `path`, checked against the config fields.
/// `None` when the file does not exist.
///
/// # Errors
///
/// Returns a message that names `path` when the file cannot be read, or does not
/// parse as a config.
pub fn read_table(path: &Path) -> Result<Option<toml::Table>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    // Parsed as a config first, so that an error names this file and its line.
    Config::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Directory of agent profiles (`agents/<name>.toml` in the config directory).
pub fn agents_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("agents"))
}

/// Names of the agent profiles in `dir`, sorted.
pub fn agent_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names
}

/// `$XDG_CONFIG_HOME/buu` or `~/.config/buu`.
pub fn config_dir() -> Option<PathBuf> {
    xdg("XDG_CONFIG_HOME", ".config").map(|p| p.join("buu"))
}

/// Default config file path.
pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("config.toml"))
}

/// Directory of prompt templates (`prompts/<name>.md`).
pub fn prompts_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("prompts"))
}

/// The user's instructions for every project (`AGENTS.md` in the config directory).
pub fn user_instructions() -> Option<PathBuf> {
    config_dir().map(|d| d.join("AGENTS.md"))
}

/// The user's skills for every project (`skills/` in the config directory).
pub fn user_skills_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("skills"))
}

/// The skill directories to load. `named` holds the ones from the config and the
/// command line. An empty result means the harness default, `.agent/skills` in
/// the working directory.
///
/// When the `user` directory exists it comes first, so a project skill replaces a
/// user skill of the same name. The project default is then listed by path,
/// because naming any directory turns the harness default off.
pub fn skill_dirs(named: Vec<PathBuf>, user: Option<PathBuf>, cwd: &Path) -> Vec<PathBuf> {
    let Some(user) = user.filter(|d| d.is_dir()) else {
        return named;
    };
    let project = cwd.join(".agent/skills");
    let mut dirs = vec![user];
    if !named.is_empty() {
        dirs.extend(named);
    } else if project.is_dir() {
        dirs.push(project);
    }
    dirs
}

/// Names of the MCP servers in the JSON file at `path`: the keys of `mcpServers`,
/// or of the top-level map.
pub fn mcp_server_names(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let map = v.get("mcpServers").unwrap_or(&v);
    let mut names: Vec<String> = map
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// Names of the skills under `dirs`: each directory that holds a `SKILL.md`.
pub fn skill_names(dirs: &[PathBuf]) -> Vec<String> {
    let mut names = Vec::new();
    for dir in dirs {
        if dir.join("SKILL.md").is_file() {
            names.extend(dir.file_name().map(|n| n.to_string_lossy().into_owned()));
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten() {
            if e.path().join("SKILL.md").is_file() {
                names.push(e.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

/// `path` with a leading `~` replaced by `home`. No shell expands a path of the
/// configuration file.
pub fn expand_home(path: &Path, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_owned(),
    }
}

fn xdg(var: &str, fallback: &str) -> Option<PathBuf> {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
        _ => std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_servers_parse_and_an_unknown_key_in_a_table_is_rejected() {
        let c = Config::parse(
            "[lsp.ruff]\ncommand = \"ruff\"\nargs = [\"server\"]\nlanguage = \"python\"\nextensions = [\"py\", \"pyi\"]\n",
        )
        .unwrap();
        let ruff = &c.lsp["ruff"];
        assert_eq!(ruff.command, "ruff");
        assert_eq!(ruff.args, ["server"]);
        assert!(ruff.handles(Path::new("a/b.py")) && ruff.handles(Path::new("c.pyi")));
        assert!(!ruff.handles(Path::new("a.pyc")));
        assert!(
            Config::parse(
                "[lsp.x]\ncommand = \"x\"\nlanguage = \"y\"\nextensions = []\nflavor = 1\n"
            )
            .is_err()
        );
        assert!(
            Config::parse("[lsp.x]\ncommand = \"x\"\n").is_err(),
            "language and extensions are required"
        );
    }

    #[test]
    fn parses_all_fields() {
        let c = Config::parse(
            "model = \"anthropic/x\"\nmodel_effort = \"high\"\nmcp_servers = \"/m.json\"\nskills = [\"/s\"]\napproval = \"off\"\ninstructions = \"hi\"\nprotect = [\".env\"]\n",
        )
        .unwrap();
        assert_eq!(c.model.as_deref(), Some("anthropic/x"));
        assert_eq!(c.model_effort.as_deref(), Some("high"));
        assert_eq!(c.skills, [PathBuf::from("/s")]);
        assert_eq!(c.approval.as_deref(), Some("off"));
        assert_eq!(c.protect, [".env"]);
    }

    #[test]
    fn ponytail_is_a_level_and_a_bad_value_is_an_error() {
        let c = Config::parse("ponytail = \"ultra\"\n").unwrap();
        assert_eq!(c.ponytail.as_deref(), Some("ultra"));
        assert_eq!(Config::default().ponytail, None);
        let e = Config::parse("ponytail = \"review\"\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("off, lite, full, ultra"), "{e}");
        assert!(Config::parse("ponytail = true\n").is_err());
    }

    #[test]
    fn the_optional_tools_can_be_turned_off() {
        let c = Config::parse("subagent = false\nmonty = false\ntodos = false\n").unwrap();
        assert_eq!(
            (c.subagent, c.monty, c.todos),
            (Some(false), Some(false), Some(false))
        );
        assert_eq!(Config::default().todos, None);
        assert_eq!(Config::default().syntax, None);
        let c = Config::parse("syntax = false\n").unwrap();
        assert_eq!(c.syntax, Some(false));
    }

    #[test]
    fn a_leading_tilde_is_the_home_directory() {
        let home = Some(Path::new("/h"));
        let at = |p: &str| expand_home(Path::new(p), home);
        assert_eq!(at("~/skills"), Path::new("/h/skills"));
        assert_eq!(at("~"), Path::new("/h"));
        assert_eq!(at("/abs/x"), Path::new("/abs/x"));
        assert_eq!(at("rel/x"), Path::new("rel/x"));
        assert_eq!(
            at("~other/x"),
            Path::new("~other/x"),
            "not the home of this user"
        );
        assert_eq!(expand_home(Path::new("~/x"), None), Path::new("~/x"));
    }

    #[test]
    fn the_users_skills_come_first_and_keep_the_project_default() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("config/skills");
        let cwd = tmp.path().join("project");
        let project = cwd.join(".agent/skills");
        let named = vec![PathBuf::from("/s")];
        std::fs::create_dir_all(&cwd).unwrap();

        // No user directory: nothing changes, and empty means the harness default.
        assert_eq!(
            skill_dirs(vec![], Some(user.clone()), &cwd),
            [] as [PathBuf; 0]
        );
        assert_eq!(skill_dirs(named.clone(), None, &cwd), named);

        std::fs::create_dir_all(&user).unwrap();
        assert_eq!(
            skill_dirs(vec![], Some(user.clone()), &cwd),
            std::slice::from_ref(&user)
        );
        // Named directories stand in for the project default, as before.
        assert_eq!(
            skill_dirs(named.clone(), Some(user.clone()), &cwd),
            [user.clone(), PathBuf::from("/s")]
        );
        std::fs::create_dir_all(&project).unwrap();
        assert_eq!(
            skill_dirs(vec![], Some(user.clone()), &cwd),
            [user, project]
        );
    }

    #[test]
    fn an_agent_profile_replaces_the_keys_it_sets() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config.toml");
        let agents = tmp.path().join("agents");
        std::fs::create_dir(&agents).unwrap();
        std::fs::write(
            &config,
            "model = \"anthropic/base\"\nmodel_effort = \"low\"\nprotect = [\".env\"]\n",
        )
        .unwrap();
        std::fs::write(
            agents.join("planner.toml"),
            "description = \"Plans work\"\nmodel = \"anthropic/plan\"\n\
             instructions = \"Plan first.\"\nbuiltin_tools = [\"read\"]\n",
        )
        .unwrap();
        let load = |name| Config::load_with_agent(Some(&config), Some(&agents), name);

        let c = load(Some("planner")).unwrap();
        assert_eq!(c.model.as_deref(), Some("anthropic/plan"));
        assert_eq!(c.instructions.as_deref(), Some("Plan first."));
        assert_eq!(c.builtin_tools, Some(vec!["read".to_owned()]));
        assert_eq!(c.description.as_deref(), Some("Plans work"));
        // Keys the profile leaves out keep the value of the config file.
        assert_eq!(c.model_effort.as_deref(), Some("low"));
        assert_eq!(c.protect, [".env"]);

        // Without a profile the config file loads as before.
        assert_eq!(load(None).unwrap().model.as_deref(), Some("anthropic/base"));
        // A profile works without a config file.
        let alone = Config::load_with_agent(None, Some(&agents), Some("planner")).unwrap();
        assert_eq!(alone.model.as_deref(), Some("anthropic/plan"));
        assert_eq!(alone.model_effort, None);
    }

    #[test]
    fn a_missing_or_broken_agent_profile_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let agents = tmp.path().join("agents");
        let load = |name| Config::load_with_agent(None, Some(&agents), Some(name)).unwrap_err();

        let err = load("planner");
        assert!(
            err.contains("planner") && err.contains("there are none"),
            "{err}"
        );

        std::fs::create_dir(&agents).unwrap();
        std::fs::write(agents.join("reviewer.toml"), "").unwrap();
        std::fs::write(agents.join("broken.toml"), "flavor = \"x\"\n").unwrap();
        std::fs::write(agents.join("notes.md"), "not a profile").unwrap();
        assert_eq!(agent_names(&agents), ["broken", "reviewer"]);
        let err = load("planner");
        assert!(err.contains("profiles: broken, reviewer"), "{err}");
        // An empty profile changes nothing.
        let empty = Config::load_with_agent(None, Some(&agents), Some("reviewer")).unwrap();
        assert_eq!(empty, Config::default());

        let err = load("broken");
        assert!(
            err.contains("broken.toml") && err.contains("flavor"),
            "{err}"
        );
        // A name is not a path.
        for name in ["../reviewer", "a/b", ""] {
            assert!(load(name).contains("not an agent profile name"), "{name}");
        }
        assert!(
            Config::load_with_agent(None, None, Some("reviewer")).is_err(),
            "no config directory"
        );
    }

    #[test]
    fn rejects_unknown_keys() {
        assert!(Config::parse("api_key = \"nope\"").is_err());
    }

    #[test]
    fn missing_file_is_default() {
        let c = Config::load(Path::new("/nonexistent/buu.toml")).unwrap();
        assert_eq!(c, Config::default());
    }

    #[test]
    fn the_example_profiles_load() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../contrib/agents");
        let names = agent_names(&dir);
        assert_eq!(
            names,
            [
                "coder",
                "default",
                "implementer",
                "planner",
                "researcher",
                "reviewer"
            ]
        );
        for name in names {
            let c = Config::load_with_agent(None, Some(&dir), Some(&name)).unwrap();
            assert!(c.description.is_some(), "{name}");
            // A profile is shared, so it leaves the model to the user's config.
            assert_eq!(c.model, None, "{name}");
            for tool in c.builtin_tools.iter().flatten() {
                assert!(
                    ["read", "write", "edit", "shell", "web_fetch", "web_search"]
                        .contains(&tool.as_str()),
                    "{name}: {tool}"
                );
            }
        }
    }
}
