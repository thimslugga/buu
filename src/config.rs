//! User configuration (`~/.config/buu/config.toml`) and XDG paths.
//!
//! Secrets never live here. Provider keys come from the environment.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Contents of `config.toml`. Every field is optional.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `provider/name` model string.
    pub model: Option<String>,
    /// Reasoning effort of the model: `auto` (default), `off`, `minimal`, `low`,
    /// `medium`, `high`, `xhigh` or `max`.
    pub effort: Option<String>,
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
    /// Show the sidebar in the interactive UI. On by default.
    pub sidebar: Option<bool>,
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
    fn parses_all_fields() {
        let c = Config::parse(
            "model = \"anthropic/x\"\neffort = \"high\"\nmcp_servers = \"/m.json\"\nskills = [\"/s\"]\napproval = \"off\"\ninstructions = \"hi\"\nprotect = [\".env\"]\n",
        )
        .unwrap();
        assert_eq!(c.model.as_deref(), Some("anthropic/x"));
        assert_eq!(c.effort.as_deref(), Some("high"));
        assert_eq!(c.skills, [PathBuf::from("/s")]);
        assert_eq!(c.approval.as_deref(), Some("off"));
        assert_eq!(c.protect, [".env"]);
    }

    #[test]
    fn the_optional_tools_can_be_turned_off() {
        let c = Config::parse("subagent = false\nmonty = false\ntodos = false\n").unwrap();
        assert_eq!(
            (c.subagent, c.monty, c.todos),
            (Some(false), Some(false), Some(false))
        );
        assert_eq!(Config::default().todos, None);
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
}
