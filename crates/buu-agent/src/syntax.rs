//! Tree-sitter tools and a syntax check.
//!
//! After a `write` or an `edit`, the syntax errors of the file go into the tool result.
//! The check never refuses or changes a write. Three read-only tools give the symbols of a
//! file, the definitions of a name in the project, and the source of one definition.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use buu_syntax::{Language, Symbol, SyntaxError, outline, syntax_errors};
use ignore::WalkBuilder;
use serde_json::{Value, json};
use strands::hooks::{AfterToolCallEvent, BeforeToolCallEvent};
use strands::tools::{FunctionTool, ToolError, ToolSource};
use strands::{LocalAgent, Plugin, TextBlock, ToolResultContent, ToolResultStatus};

use crate::extension::Extension;
use crate::protect::Protect;

/// The tool that lists the symbols of a file.
pub const OUTLINE: &str = "outline";
/// The tool that finds the definitions of a name.
pub const FIND: &str = "find_symbol";
/// The tool that returns the source of a definition.
pub const GET: &str = "get_symbol";

/// The last line of the block. The parser misreads rare valid syntax, such as a unit
/// struct with a `where` clause or a type import in TypeScript.
const MISREAD: &str = "If the code is valid, ignore this: the parser can misread rare syntax.";

/// A file over this size is not read.
const MAX_FILE: u64 = 1024 * 1024;
/// Errors in the block that a `write` or an `edit` gets.
const MAX_ERRORS: usize = 10;
/// Lines of an outline.
const MAX_OUTLINE: usize = 200;
/// Definitions that `find_symbol` returns.
const MAX_FOUND: usize = 50;
/// Definitions that `get_symbol` returns.
const MAX_SOURCES: usize = 5;
/// Lines of source that `get_symbol` returns.
const MAX_SOURCE_LINES: usize = 200;
/// Files that a search reads.
const MAX_FILES: usize = 5000;

/// The extension: a plugin with the two hooks and the three tools.
pub struct SyntaxExtension {
    inner: Arc<Inner>,
}

impl SyntaxExtension {
    /// `root` is the working directory. A path of a tool that is not absolute starts there.
    #[must_use]
    pub fn new(root: PathBuf, protect: Protect) -> Self {
        Self {
            inner: Arc::new(Inner {
                root,
                protect,
                broken: Mutex::new(HashSet::new()),
            }),
        }
    }
}

struct Inner {
    root: PathBuf,
    protect: Protect,
    /// The calls of `write` and `edit` whose file had errors before the call.
    broken: Mutex<HashSet<String>>,
}

/// A definition that a search found.
struct Hit {
    path: PathBuf,
    symbol: Symbol,
}

impl Inner {
    fn absolute(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.root.join(p)
        }
    }

    /// The path as the model sees it: relative to the working directory when it can be.
    fn shown(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    fn guard(&self, tool: &str, path: &Path) -> Result<(), ToolError> {
        if self.protect.is_protected(&path.to_string_lossy()) {
            return Err(ToolError::msg(format!(
                "{} is protected by buu; {tool} was blocked",
                self.shown(path)
            )));
        }
        Ok(())
    }

    fn broken(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.broken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The syntax errors of the file on disk. `None` when the file has no grammar, is
    /// protected, is too large or cannot be read.
    async fn errors_of(&self, path: &Path) -> Option<Vec<SyntaxError>> {
        let language = Language::for_path(path)?;
        if self.protect.is_protected(&path.to_string_lossy()) {
            return None;
        }
        if tokio::fs::metadata(path).await.ok()?.len() > MAX_FILE {
            return None;
        }
        let text = tokio::fs::read_to_string(path).await.ok()?;
        Some(syntax_errors(language, &text))
    }

    fn block(&self, path: &Path, errors: &[SyntaxError], before: bool) -> String {
        let shown = self.shown(path);
        let mut out = vec![if before {
            "Syntax errors (tree-sitter), present before this edit:".to_owned()
        } else {
            "Syntax errors (tree-sitter):".to_owned()
        }];
        out.extend(
            errors
                .iter()
                .take(MAX_ERRORS)
                .map(|e| format!("{shown}:{}:{} {}", e.line, e.column, e.message)),
        );
        if errors.len() > MAX_ERRORS {
            out.push(format!("... and {} more", errors.len() - MAX_ERRORS));
        }
        out.push(MISREAD.to_owned());
        out.join("\n")
    }

    fn outline(&self, input: &Value) -> Result<String, ToolError> {
        let path = self.absolute(text_arg(input, "path")?);
        self.guard(OUTLINE, &path)?;
        let kind = input.get("kind").and_then(Value::as_str);
        let language = Language::for_path(&path)
            .ok_or_else(|| ToolError::msg(format!("no grammar for {}", self.shown(&path))))?;
        let text = read_text(&path)?;
        let symbols = outline(language, &text).ok_or_else(|| {
            ToolError::msg("the parse did not finish: the file is too large or has a NUL byte")
        })?;
        let mut lines = vec![format!("{} ({})", self.shown(&path), language.name())];
        let shown: Vec<_> = symbols
            .iter()
            .filter(|s| kind.is_none_or(|k| s.kind == k))
            .collect();
        lines.extend(shown.iter().take(MAX_OUTLINE).map(|s| {
            format!(
                "{}{}-{}  {} {}",
                "  ".repeat(s.depth as usize),
                s.start_line,
                s.end_line,
                s.kind,
                s.name
            )
        }));
        if shown.len() > MAX_OUTLINE {
            lines.push(format!("... and {} more", shown.len() - MAX_OUTLINE));
        }
        Ok(lines.join("\n"))
    }

    /// The definitions of `name` in a file or in the files under a directory.
    fn search(&self, name: &str, target: &Path, limit: usize) -> Result<Vec<Hit>, ToolError> {
        self.guard(FIND, target)?;
        let mut hits = Vec::new();
        let protect = self.protect.clone();
        let mut walk = WalkBuilder::new(target);
        walk.require_git(false)
            .filter_entry(move |e| !protect.is_protected(&e.path().to_string_lossy()));
        let mut files = 0;
        for entry in walk.build().flatten() {
            let path = entry.path();
            let Some(language) = Language::for_path(path) else {
                continue;
            };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            files += 1;
            if files > MAX_FILES || hits.len() >= limit {
                break;
            }
            let Ok(text) = read_text(path) else { continue };
            let Some(symbols) = outline(language, &text) else {
                continue;
            };
            for symbol in symbols.into_iter().filter(|s| s.name == name) {
                if hits.len() < limit {
                    hits.push(Hit {
                        path: path.to_path_buf(),
                        symbol,
                    });
                }
            }
        }
        Ok(hits)
    }

    fn find(&self, input: &Value) -> Result<String, ToolError> {
        let (name, target) = self.name_and_target(input)?;
        let hits = self.search(name, &target, MAX_FOUND)?;
        if hits.is_empty() {
            return Ok(format!("No definition of {name}."));
        }
        let lines: Vec<String> = hits
            .iter()
            .map(|h| {
                format!(
                    "{}:{} {} {}",
                    self.shown(&h.path),
                    h.symbol.start_line,
                    h.symbol.kind,
                    h.symbol.name
                )
            })
            .collect();
        Ok(lines.join("\n"))
    }

    fn get(&self, input: &Value) -> Result<String, ToolError> {
        let (name, target) = self.name_and_target(input)?;
        let hits = self.search(name, &target, MAX_SOURCES)?;
        if hits.is_empty() {
            return Ok(format!("No definition of {name}."));
        }
        let mut out: Vec<String> = Vec::new();
        for hit in &hits {
            let (start, end) = (hit.symbol.start_line, hit.symbol.end_line);
            out.push(format!(
                "{}:{start}-{end} {} {}",
                self.shown(&hit.path),
                hit.symbol.kind,
                hit.symbol.name
            ));
            let text = read_text(&hit.path)?;
            out.extend(
                text.lines()
                    .enumerate()
                    .skip(start as usize - 1)
                    .take((end - start) as usize + 1)
                    .map(|(i, l)| format!("{}\t{l}", i + 1)),
            );
        }
        if out.len() > MAX_SOURCE_LINES {
            let more = out.len() - MAX_SOURCE_LINES;
            out.truncate(MAX_SOURCE_LINES);
            out.push(format!("... and {more} more lines"));
        }
        Ok(out.join("\n"))
    }

    fn name_and_target<'a>(&self, input: &'a Value) -> Result<(&'a str, PathBuf), ToolError> {
        let name = text_arg(input, "name")?;
        let target = input
            .get("path")
            .and_then(Value::as_str)
            .map_or_else(|| self.root.clone(), |p| self.absolute(p));
        Ok((name, target))
    }
}

fn text_arg<'a>(input: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::msg(format!("{key} is required")))
}

fn read_text(path: &Path) -> Result<String, ToolError> {
    let size = std::fs::metadata(path)
        .map_err(|e| ToolError::msg(format!("{}: {e}", path.display())))?
        .len();
    if size > MAX_FILE {
        return Err(ToolError::msg(format!(
            "{} is larger than 1 MiB",
            path.display()
        )));
    }
    std::fs::read_to_string(path).map_err(|e| ToolError::msg(format!("{}: {e}", path.display())))
}

struct SyntaxPlugin(Arc<Inner>);

fn tool(
    inner: &Arc<Inner>,
    name: &'static str,
    description: &'static str,
    schema: Value,
    run: fn(&Inner, &Value) -> Result<String, ToolError>,
) -> ToolSource {
    let inner = inner.clone();
    FunctionTool::builder(name, description)
        .input_schema(schema)
        .callback(move |input, _ctx| {
            let inner = inner.clone();
            async move {
                let text = tokio::task::spawn_blocking(move || run(&inner, &input))
                    .await
                    .map_err(|e| ToolError::msg(e.to_string()))??;
                Ok::<Value, ToolError>(Value::from(text))
            }
        })
        .into()
}

fn edited_path(tool_use: &strands::ToolUse, inner: &Inner) -> Option<PathBuf> {
    if !matches!(tool_use.name.as_str(), "write" | "edit") {
        return None;
    }
    let path = tool_use.input.get("path").and_then(Value::as_str)?;
    Some(inner.absolute(path))
}

#[strands::async_trait]
impl Plugin for SyntaxPlugin {
    fn name(&self) -> &'static str {
        "buu:syntax"
    }

    async fn init_agent(&self, agent: &mut LocalAgent) -> strands::Result<()> {
        let inner = self.0.clone();
        agent.add_async_hook::<BeforeToolCallEvent>(move |event| {
            let inner = inner.clone();
            Box::pin(async move {
                let tool_use = event.tool_use();
                let Some(path) = edited_path(tool_use, &inner) else {
                    return;
                };
                if inner.errors_of(&path).await.is_some_and(|e| !e.is_empty()) {
                    inner.broken().insert(tool_use.tool_use_id.clone());
                }
            })
        });
        let inner = self.0.clone();
        agent.add_async_hook::<AfterToolCallEvent>(move |event| {
            let inner = inner.clone();
            Box::pin(async move {
                let tool_use = event.tool_use();
                let before = inner.broken().remove(&tool_use.tool_use_id);
                let Some(path) = edited_path(tool_use, &inner) else {
                    return;
                };
                if !matches!(event.result().status, ToolResultStatus::Success) {
                    return;
                }
                let Some(errors) = inner.errors_of(&path).await else {
                    return;
                };
                if errors.is_empty() {
                    return;
                }
                let block = inner.block(&path, &errors, before);
                event
                    .result_mut()
                    .content
                    .push(ToolResultContent::Text(TextBlock::new(block)));
            })
        });
        Ok(())
    }

    fn get_tools(&self) -> Vec<ToolSource> {
        let name_and_path = |extra: &str| {
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "The exact name of the definition."},
                    "path": {"type": "string", "description": extra}
                },
                "required": ["name"]
            })
        };
        vec![
            tool(
                &self.0,
                OUTLINE,
                "The symbols of one file with their line ranges: functions, methods, types, traits, enums, constants, classes and modules. Call read with a range to see the code.",
                json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "The file."},
                        "kind": {"type": "string", "description": "Keep one kind: function, method, class, struct, enum, trait, interface, type, const, module or impl."}
                    },
                    "required": ["path"]
                }),
                Inner::outline,
            ),
            tool(
                &self.0,
                FIND,
                "Where a name is defined, in one file or in the project. It follows .gitignore.",
                name_and_path("A file or a directory. The default is the working directory."),
                Inner::find,
            ),
            tool(
                &self.0,
                GET,
                "The source of a definition, with line numbers. It follows .gitignore.",
                name_and_path("A file or a directory. The default is the working directory."),
                Inner::get,
            ),
        ]
    }
}

#[strands::async_trait]
impl Extension for SyntaxExtension {
    fn name(&self) -> &'static str {
        "syntax"
    }

    fn plugins(&self) -> Vec<Arc<dyn Plugin>> {
        vec![Arc::new(SyntaxPlugin(self.inner.clone()))]
    }
}
