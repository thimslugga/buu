//! Path protection: a plugin that blocks tool calls touching protected paths.
//!
//! `read`, `write` and `edit` are checked exactly, on the normalized path, so
//! `..` tricks do not work. `shell` is checked best-effort: a command that
//! mentions a protected entry literally is blocked, but a shell can build a
//! path in ways no string check catches. Treat protection as a guard against
//! mistakes, not a sandbox.

use std::path::{Component, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use strands::agent::LocalAgent;
use strands::hooks::BeforeToolCallEvent;
use strands::plugins::Plugin;

use crate::extension::Extension;

/// A set of protected paths.
#[derive(Debug, Clone, Default)]
pub struct Protect {
    entries: Vec<String>,
    cwd: PathBuf,
    home: Option<PathBuf>,
}

impl Protect {
    /// `entries` are paths (`~` and relative paths allowed) or bare names such
    /// as `.env`, which match any path component with that name.
    pub fn new(entries: Vec<String>, cwd: PathBuf, home: Option<PathBuf>) -> Self {
        Self { entries, cwd, home }
    }

    /// True when `path` is, or is inside, a protected entry.
    pub fn is_protected(&self, path: &str) -> bool {
        let p = self.normalize(path);
        self.entries.iter().any(|e| {
            if !e.contains('/') && !e.starts_with('~') {
                p.components()
                    .any(|c| matches!(c, Component::Normal(n) if n == e.as_str()))
            } else {
                p.starts_with(self.normalize(e))
            }
        })
    }

    /// Best-effort: true when a shell command mentions a protected entry.
    pub fn command_touches(&self, command: &str) -> bool {
        self.entries.iter().any(|e| {
            let needle = match (e.strip_prefix("~/"), &self.home) {
                (Some(rest), Some(h)) => h.join(rest).display().to_string(),
                _ => e.clone(),
            };
            command.contains(&needle) || command.contains(e.as_str())
        })
    }

    /// Why a tool call is blocked, if it is.
    pub fn check(&self, tool: &str, input: &Value) -> Option<String> {
        match tool {
            "read" | "write" | "edit" => {
                let path = input.get("path")?.as_str()?;
                self.is_protected(path)
                    .then(|| format!("{path} is protected by buu; {tool} was blocked"))
            }
            "shell" => {
                let cmd = input.get("command")?.as_str()?;
                self.command_touches(cmd)
                    .then(|| "the command mentions a protected path; blocked by buu".to_owned())
            }
            _ => None,
        }
    }

    /// Absolute, lexically normalized path: `~` expanded, `.` and `..` resolved.
    pub(crate) fn normalize(&self, raw: &str) -> PathBuf {
        let expanded = match (raw.strip_prefix("~/"), raw == "~", &self.home) {
            (Some(rest), _, Some(h)) => h.join(rest),
            (_, true, Some(h)) => h.clone(),
            _ => PathBuf::from(raw),
        };
        let abs = if expanded.is_absolute() {
            expanded
        } else {
            self.cwd.join(expanded)
        };
        let mut out = PathBuf::new();
        for c in abs.components() {
            match c {
                Component::ParentDir => {
                    out.pop();
                }
                Component::CurDir => {}
                other => out.push(other.as_os_str()),
            }
        }
        out
    }
}

struct ProtectPlugin(Protect);

#[strands::async_trait]
impl Plugin for ProtectPlugin {
    fn name(&self) -> &'static str {
        "buu:protect"
    }

    async fn init_agent(&self, agent: &mut LocalAgent) -> strands::Result<()> {
        let protect = self.0.clone();
        agent.add_hook(move |event: &mut BeforeToolCallEvent| {
            let tu = event.tool_use();
            if let Some(reason) = protect.check(&tu.name, &tu.input) {
                event.set_cancel(reason);
            }
        });
        Ok(())
    }
}

/// The extension that installs the protection hook.
pub struct ProtectExtension(pub Protect);

#[strands::async_trait]
impl Extension for ProtectExtension {
    fn name(&self) -> &'static str {
        "protect"
    }

    fn plugins(&self) -> Vec<Arc<dyn Plugin>> {
        vec![Arc::new(ProtectPlugin(self.0.clone()))]
    }
}

/// Resolves the protect list from config, with the current directory and `$HOME`.
pub fn from_config(entries: &[String]) -> Option<ProtectExtension> {
    if entries.is_empty() {
        return None;
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    Some(ProtectExtension(Protect::new(entries.to_vec(), cwd, home)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn p(entries: &[&str]) -> Protect {
        Protect::new(
            entries.iter().map(|s| (*s).to_owned()).collect(),
            PathBuf::from("/work/proj"),
            Some(PathBuf::from("/home/me")),
        )
    }

    #[test]
    fn bare_names_match_any_component() {
        let pr = p(&[".env", ".git"]);
        assert!(pr.is_protected("/work/proj/.env"));
        assert!(pr.is_protected("sub/.env"));
        assert!(pr.is_protected("/work/proj/.git/config"));
        assert!(!pr.is_protected("/work/proj/env.rs"));
        assert!(!pr.is_protected("/work/proj/.environment"));
    }

    #[test]
    fn paths_match_by_prefix_and_tilde_expands() {
        let pr = p(&["~/.ssh", "secrets"]);
        assert!(pr.is_protected("/home/me/.ssh/id_ed25519"));
        assert!(pr.is_protected("~/.ssh/config"));
        assert!(!pr.is_protected("/home/me/.sshx/a"));
        assert!(pr.is_protected("secrets/a.txt"));
        assert!(pr.is_protected("/work/proj/secrets"));
    }

    #[test]
    fn dotdot_cannot_escape_the_check() {
        let pr = p(&["~/.ssh"]);
        assert!(pr.is_protected("/work/proj/../../home/me/.ssh/id"));
        assert!(pr.is_protected("/home/me/x/../.ssh/id"));
    }

    #[test]
    fn check_covers_file_tools_and_shell() {
        let pr = p(&[".env"]);
        assert!(
            pr.check("write", &json!({"path": "/work/proj/.env", "content": "x"}))
                .is_some()
        );
        assert!(
            pr.check("read", &json!({"path": "/work/proj/.env"}))
                .is_some()
        );
        assert!(
            pr.check("read", &json!({"path": "/work/proj/a.rs"}))
                .is_none()
        );
        assert!(pr.check("shell", &json!({"command": "cat .env"})).is_some());
        assert!(pr.check("shell", &json!({"command": "ls"})).is_none());
        assert!(pr.check("web_fetch", &json!({"url": ".env"})).is_none());
    }
}
