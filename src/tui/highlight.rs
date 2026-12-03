//! Syntax highlighting. syntect parses a line into scopes, and this module maps
//! the scopes to a few token kinds that a `Theme` colours.

use std::path::Path;
use std::sync::OnceLock;

use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxSet};

/// The kind of a piece of code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    Plain,
    Keyword,
    Str,
    Comment,
    Number,
    Type,
    Func,
}

/// Lines longer than this stay plain: the regular expressions get slow.
const MAX_LINE: usize = 400;

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// Scope prefixes and the token kind each one gives.
fn rules() -> &'static [(Scope, Tok)] {
    static RULES: OnceLock<Vec<(Scope, Tok)>> = OnceLock::new();
    RULES.get_or_init(|| {
        [
            ("comment", Tok::Comment),
            ("string", Tok::Str),
            ("constant.numeric", Tok::Number),
            ("constant.language", Tok::Number),
            ("constant.character", Tok::Str),
            ("entity.name.function", Tok::Func),
            ("support.function", Tok::Func),
            ("variable.function", Tok::Func),
            ("entity.name.type", Tok::Type),
            ("entity.name.class", Tok::Type),
            ("entity.name.struct", Tok::Type),
            ("entity.name.enum", Tok::Type),
            ("entity.name.trait", Tok::Type),
            ("entity.name.tag", Tok::Keyword),
            ("support.type", Tok::Type),
            ("support.class", Tok::Type),
            ("storage", Tok::Keyword),
            ("keyword", Tok::Keyword),
        ]
        .into_iter()
        .filter_map(|(s, t)| Scope::new(s).ok().map(|s| (s, t)))
        .collect()
    })
}

/// The token kind of the innermost scope that has a rule.
fn classify(stack: &ScopeStack) -> Tok {
    for scope in stack.as_slice().iter().rev() {
        for (prefix, tok) in rules() {
            if prefix.is_prefix_of(*scope) {
                return *tok;
            }
        }
    }
    Tok::Plain
}

/// Highlights the lines of one file or code block, in order.
pub struct Highlighter {
    state: ParseState,
    stack: ScopeStack,
}

impl Highlighter {
    /// For a code-fence language or a file extension. `None` when no syntax matches.
    pub fn for_token(token: &str) -> Option<Self> {
        let token = match token.to_ascii_lowercase().as_str() {
            "ts" | "tsx" | "jsx" | "typescript" | "mjs" | "cjs" => "js".to_owned(),
            "sh" | "shell" | "zsh" | "console" => "bash".to_owned(),
            "jsonc" | "jsonl" => "json".to_owned(),
            "yml" => "yaml".to_owned(),
            other => other.to_owned(),
        };
        let syntax = syntaxes().find_syntax_by_token(&token)?;
        Some(Self {
            state: ParseState::new(syntax),
            stack: ScopeStack::new(),
        })
    }

    /// For a file path, by its extension or its name (`Makefile`).
    pub fn for_path(path: &str) -> Option<Self> {
        let p = Path::new(path);
        p.extension()
            .and_then(|e| e.to_str())
            .and_then(Self::for_token)
            .or_else(|| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .and_then(Self::for_token)
            })
    }

    /// Splits `line` (without its newline) into pieces by token kind.
    pub fn line(&mut self, line: &str) -> Vec<(Tok, String)> {
        let plain = || vec![(Tok::Plain, line.to_owned())];
        if line.len() > MAX_LINE {
            return plain();
        }
        let Ok(ops) = self.state.parse_line(&format!("{line}\n"), syntaxes()) else {
            return plain();
        };
        let mut out: Vec<(Tok, String)> = Vec::new();
        let mut push = |tok: Tok, text: &str| {
            if text.is_empty() {
                return;
            }
            match out.last_mut() {
                Some((t, s)) if *t == tok => s.push_str(text),
                _ => out.push((tok, text.to_owned())),
            }
        };
        let mut pos = 0;
        for (at, op) in ops {
            let at = at.min(line.len());
            if at > pos {
                let Some(text) = line.get(pos..at) else {
                    return plain();
                };
                push(classify(&self.stack), text);
                pos = at;
            }
            if self.stack.apply(&op).is_err() {
                return plain();
            }
        }
        if let Some(rest) = line.get(pos..) {
            push(classify(&self.stack), rest);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_tokens_are_classified() {
        let mut h = Highlighter::for_path("/src/lib.rs").unwrap();
        let toks = h.line("pub fn add(a: i32) -> i32 { 42 } // sum \"x\"");
        let kind = |text: &str| toks.iter().find(|(_, s)| s.contains(text)).map(|(t, _)| *t);
        assert_eq!(kind("fn"), Some(Tok::Keyword));
        assert_eq!(kind("add"), Some(Tok::Func));
        assert_eq!(kind("42"), Some(Tok::Number));
        assert_eq!(kind("sum"), Some(Tok::Comment));
        // The pieces join back into the line.
        let joined: String = toks.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(joined, "pub fn add(a: i32) -> i32 { 42 } // sum \"x\"");
    }

    #[test]
    fn state_carries_across_lines() {
        let mut h = Highlighter::for_token("rust").unwrap();
        h.line("/* open");
        assert_eq!(
            h.line("still a comment"),
            [(Tok::Comment, "still a comment".to_owned())]
        );
    }

    #[test]
    fn unknown_languages_have_no_highlighter() {
        assert!(Highlighter::for_token("no-such-language").is_none());
        assert!(Highlighter::for_path("/a/file.zzz").is_none());
    }
}
