//! Command-line tools.
//!
//! Each TOML file in `~/.config/buu/tools/` describes an external program.
//!
//! ```toml
//! name = "word_count"
//! description = "Count the words in some text."
//! command = "./wc.sh"          # relative paths are relative to this file
//! args = []
//! timeout_secs = 30
//!
//! [input_schema]
//! type = "object"
//! required = ["text"]
//! [input_schema.properties.text]
//! type = "string"
//! ```
//!
//! The program gets the tool input as JSON on stdin and answers on stdout. A
//! non-zero exit is a tool error with stderr as the message. These tools are
//! not sandboxed (the program is yours), but they pass the same approval gate
//! as `write` and `shell`.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use strands::tools::{FunctionTool, ToolError, ToolSource};
use tokio::io::AsyncWriteExt;

use crate::extension::Extension;

/// Longest stdout kept, in bytes.
const MAX_OUTPUT: usize = 64 * 1024;

/// Names the harness already uses.
const RESERVED: &[&str] = &[
    "shell",
    "read",
    "write",
    "edit",
    "web_fetch",
    "web_search",
    "programmatic_tool_caller",
    "subagent",
    "lsp_diagnostics",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Def {
    name: String,
    description: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default = "default_timeout")]
    timeout_secs: u64,
    input_schema: Option<toml::Table>,
}

fn default_timeout() -> u64 {
    30
}

/// Tools found in a directory, and a warning for every file that was skipped.
pub struct Loaded {
    pub tools: Vec<FunctionTool>,
    pub warnings: Vec<String>,
}

/// Loads every `*.toml` in `dir`. A missing directory gives no tools.
pub fn load_dir(dir: &Path) -> Loaded {
    let mut out = Loaded {
        tools: Vec::new(),
        warnings: Vec::new(),
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    let mut seen = std::collections::HashSet::new();
    for f in files {
        match load_file(&f) {
            Ok(tool) => {
                let name = tool_name(&tool);
                if seen.insert(name.clone()) {
                    out.tools.push(tool);
                } else {
                    out.warnings.push(format!(
                        "{}: duplicate tool name {name}, skipped",
                        f.display()
                    ));
                }
            }
            Err(e) => out.warnings.push(format!("{}: {e}", f.display())),
        }
    }
    out
}

fn tool_name(t: &FunctionTool) -> String {
    use strands::tools::Tool;
    t.name().to_owned()
}

fn load_file(path: &Path) -> Result<FunctionTool, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let def: Def = toml::from_str(&text).map_err(|e| e.to_string())?;
    if def.name.is_empty()
        || !def
            .name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "invalid tool name {:?} (use letters, digits, _ and -)",
            def.name
        ));
    }
    if RESERVED.contains(&def.name.as_str()) {
        return Err(format!("{:?} is a built-in tool name", def.name));
    }
    let base = path.parent().unwrap_or(Path::new("."));
    let command = if def.command.starts_with("./") || def.command.starts_with("../") {
        base.join(&def.command).display().to_string()
    } else {
        def.command.clone()
    };
    let schema = match def.input_schema {
        Some(t) => serde_json::to_value(t).map_err(|e| e.to_string())?,
        None => serde_json::json!({"type": "object", "properties": {}}),
    };
    let args = def.args.clone();
    let timeout = Duration::from_secs(def.timeout_secs.clamp(1, 600));
    Ok(FunctionTool::builder(def.name.clone(), def.description)
        .input_schema(schema)
        .callback(move |input, _ctx| {
            let (command, args) = (command.clone(), args.clone());
            async move { run(&command, &args, &input, timeout).await.map(Into::into) }
        }))
}

async fn run(
    command: &str,
    args: &[String],
    input: &serde_json::Value,
    timeout: Duration,
) -> Result<String, ToolError> {
    let mut child = tokio::process::Command::new(command)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| ToolError::msg(format!("cannot start {command}: {e}")))?;
    let stdin = child.stdin.take();
    let body = input.to_string();
    let feed = async move {
        if let Some(mut stdin) = stdin {
            // A program that ignores its input may close stdin early; that is fine.
            let _ = stdin.write_all(body.as_bytes()).await;
        }
    };
    // The write and the read run together, both under the timeout. A pipe holds about
    // 64 KiB: a write that ends first blocks on a program that answers before it has
    // read all of its input, or that never reads.
    let both = async { tokio::join!(feed, child.wait_with_output()).1 };
    let out = tokio::time::timeout(timeout, both)
        .await
        .map_err(|_| ToolError::msg(format!("{command} timed out after {}s", timeout.as_secs())))?
        .map_err(|e| ToolError::msg(format!("{command} failed: {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(ToolError::msg(format!(
            "{command} exited with {}: {}",
            out.status,
            err.trim()
        )));
    }
    let mut text =
        String::from_utf8_lossy(&out.stdout[..out.stdout.len().min(MAX_OUTPUT)]).into_owned();
    if out.stdout.len() > MAX_OUTPUT {
        text.push_str("\n[output truncated]");
    }
    Ok(text)
}

/// Extension wrapping the loaded tools.
pub struct CliToolsExtension(pub Vec<FunctionTool>);

#[strands::async_trait]
impl Extension for CliToolsExtension {
    fn name(&self) -> &'static str {
        "cli-tools"
    }

    fn tools(&self) -> Vec<ToolSource> {
        self.0.iter().cloned().map(Into::into).collect()
    }
}

/// The default tools directory, `~/.config/buu/tools`.
pub fn default_dir() -> Option<PathBuf> {
    buu_config::config::config_dir().map(|d| d.join("tools"))
}

/// Builds the extension from a directory, or `None` when it holds no tools.
pub fn extension_from(dir: &Path) -> (Option<Arc<dyn Extension>>, Vec<String>) {
    let loaded = load_dir(dir);
    let ext = (!loaded.tools.is_empty())
        .then(|| Arc::new(CliToolsExtension(loaded.tools)) as Arc<dyn Extension>);
    (ext, loaded.warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, file: &str, text: &str) {
        std::fs::write(dir.join(file), text).unwrap();
    }

    #[test]
    fn loads_valid_files_and_warns_on_bad_ones() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "a.toml",
            "name='a'\ndescription='x'\ncommand='cat'\n",
        );
        write(
            d.path(),
            "dup.toml",
            "name='a'\ndescription='x'\ncommand='cat'\n",
        );
        write(
            d.path(),
            "shell.toml",
            "name='shell'\ndescription='x'\ncommand='cat'\n",
        );
        write(
            d.path(),
            "bad name.toml",
            "name='no spaces'\ndescription='x'\ncommand='cat'\n",
        );
        write(d.path(), "junk.toml", "not toml at all [");
        write(
            d.path(),
            "extra.toml",
            "name='e'\ndescription='x'\ncommand='cat'\nbogus=1\n",
        );
        write(d.path(), "ignored.txt", "x");
        let l = load_dir(d.path());
        assert_eq!(l.tools.len(), 1, "{:?}", l.warnings);
        assert_eq!(l.warnings.len(), 5, "{:?}", l.warnings);
        assert!(l.warnings.iter().any(|w| w.contains("built-in")));
        assert!(l.warnings.iter().any(|w| w.contains("duplicate")));
    }

    /// More than a pipe holds, so a program that does not read blocks the writer.
    fn large_input() -> serde_json::Value {
        serde_json::json!({"text": "x".repeat(300_000)})
    }

    #[tokio::test]
    async fn a_large_input_reaches_a_program_that_answers_while_it_reads() {
        let input = large_input();
        let call = run("cat", &[], &input, Duration::from_secs(5));
        let out = tokio::time::timeout(Duration::from_secs(20), call)
            .await
            .expect("the tool call hung")
            .unwrap();
        assert!(out.ends_with("[output truncated]"), "{}", out.len());
    }

    #[tokio::test]
    async fn the_timeout_covers_a_program_that_never_reads_its_input() {
        let args = ["30".to_owned()];
        let input = large_input();
        let call = run("sleep", &args, &input, Duration::from_secs(1));
        let error = tokio::time::timeout(Duration::from_secs(20), call)
            .await
            .expect("the tool call hung")
            .unwrap_err();
        assert!(
            format!("{error:?}").contains("timed out after 1s"),
            "{error:?}"
        );
    }

    #[test]
    fn missing_dir_is_empty() {
        let l = load_dir(Path::new("/nonexistent/tools"));
        assert!(l.tools.is_empty() && l.warnings.is_empty());
    }
}
