//! Symbols and syntax errors of source files, from tree-sitter.
//!
//! The crate has no Strands type and no async code. A grammar is a Cargo feature, and a
//! path whose grammar is not built has no [`Language`].

mod errors;
mod outline;

use std::ops::ControlFlow;
use std::path::Path;
use std::time::{Duration, Instant};

pub use errors::{SyntaxError, syntax_errors};
pub use outline::{Symbol, outline};

/// How long a parse may run. A file that needs more is skipped.
pub const PARSE_LIMIT: Duration = Duration::from_millis(100);

/// A language that buu reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    /// The TSX grammar also reads JSX, so it serves `.js` and `.jsx` too.
    Tsx,
    Bash,
}

impl Language {
    /// The language of a file, by its extension. `None` when the extension is unknown or
    /// the grammar is not built.
    ///
    /// `ts`, `mts` and `cts` use the TypeScript grammar. `tsx`, `jsx`, `js`, `mjs` and
    /// `cjs` use the TSX grammar. The TSX grammar reads `<T>value` as JSX and reports an
    /// error for valid TypeScript, so a `.ts` file never uses it.
    #[must_use]
    pub fn for_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        let language = match ext.as_str() {
            "rs" => Self::Rust,
            "py" | "pyi" => Self::Python,
            "ts" | "mts" | "cts" => Self::TypeScript,
            "tsx" | "jsx" | "js" | "mjs" | "cjs" => Self::Tsx,
            "sh" | "bash" => Self::Bash,
            _ => return None,
        };
        language.grammar().map(|_| language)
    }

    /// The name that the tools show.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::Tsx => "tsx",
            Self::Bash => "bash",
        }
    }

    #[cfg_attr(
        all(
            feature = "rust",
            feature = "python",
            feature = "typescript",
            feature = "bash"
        ),
        expect(
            clippy::unnecessary_wraps,
            reason = "a build without a grammar feature returns None"
        )
    )]
    fn grammar(self) -> Option<tree_sitter::Language> {
        match self {
            #[cfg(feature = "rust")]
            Self::Rust => Some(tree_sitter_rust::LANGUAGE.into()),
            #[cfg(not(feature = "rust"))]
            Self::Rust => None,
            #[cfg(feature = "python")]
            Self::Python => Some(tree_sitter_python::LANGUAGE.into()),
            #[cfg(not(feature = "python"))]
            Self::Python => None,
            #[cfg(feature = "typescript")]
            Self::TypeScript => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
            #[cfg(feature = "typescript")]
            Self::Tsx => Some(tree_sitter_typescript::LANGUAGE_TSX.into()),
            #[cfg(not(feature = "typescript"))]
            Self::TypeScript | Self::Tsx => None,
            #[cfg(feature = "bash")]
            Self::Bash => Some(tree_sitter_bash::LANGUAGE.into()),
            #[cfg(not(feature = "bash"))]
            Self::Bash => None,
        }
    }
}

/// Parses `text`. `None` when the grammar is not built, when the parse passes `limit`, or
/// when the text has a NUL byte: tree-sitter reads a NUL byte as the end of the input and
/// reports errors that the file does not have.
pub(crate) fn parse(language: Language, text: &str, limit: Duration) -> Option<tree_sitter::Tree> {
    if text.as_bytes().contains(&0) {
        return None;
    }
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&language.grammar()?).ok()?;
    let start = Instant::now();
    let mut stop = |_: &tree_sitter::ParseState| {
        if start.elapsed() >= limit {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let options = tree_sitter::ParseOptions::new().progress_callback(&mut stop);
    let bytes = text.as_bytes();
    parser.parse_with_options(
        &mut |i, _| bytes.get(i..).unwrap_or_default(),
        None,
        Some(options),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_picks_the_language() {
        let pick = |p: &str| Language::for_path(Path::new(p));
        assert_eq!(pick("a/b.rs"), Some(Language::Rust));
        assert_eq!(pick("a.PY"), Some(Language::Python));
        assert_eq!(pick("a.pyi"), Some(Language::Python));
        assert_eq!(pick("a.ts"), Some(Language::TypeScript));
        assert_eq!(pick("a.mts"), Some(Language::TypeScript));
        assert_eq!(pick("a.tsx"), Some(Language::Tsx));
        assert_eq!(pick("a.js"), Some(Language::Tsx));
        assert_eq!(pick("a.jsx"), Some(Language::Tsx));
        assert_eq!(pick("a.sh"), Some(Language::Bash));
        assert_eq!(pick("a.txt"), None);
        assert_eq!(pick("Makefile"), None);
    }

    #[test]
    fn a_parse_that_passes_the_limit_gives_no_tree() {
        let big = "fn f() { let x = 1; }\n".repeat(50_000);
        assert!(parse(Language::Rust, &big, Duration::ZERO).is_none());
        assert!(parse(Language::Rust, "fn f() {}\n", PARSE_LIMIT).is_some());
    }

    #[test]
    fn text_with_a_nul_byte_is_not_parsed() {
        assert!(parse(Language::Rust, "fn f() {}\n\0\n", PARSE_LIMIT).is_none());
    }
}
