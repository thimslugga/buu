//! The syntax errors of a text.

use crate::{Language, PARSE_LIMIT, parse};

/// One syntax error. Lines and columns count from one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// The longest snippet of an error node.
const SNIPPET: usize = 80;

/// The syntax errors of `text`, in file order. The list is empty for a text without
/// errors, for a text with a NUL byte and for a parse that passes [`PARSE_LIMIT`]. A
/// column counts bytes.
#[must_use]
pub fn syntax_errors(language: Language, text: &str) -> Vec<SyntaxError> {
    let Some(tree) = parse(language, text, PARSE_LIMIT) else {
        return Vec::new();
    };
    let mut errors = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if !node.has_error() {
            continue;
        }
        let message = if node.is_missing() {
            format!("missing `{}`", node.kind())
        } else if node.is_error() {
            snippet(text, node)
        } else {
            let mut cursor = node.walk();
            // Reversed, so that the first child comes off the stack first.
            let children: Vec<_> = node.children(&mut cursor).collect();
            stack.extend(children.into_iter().rev());
            continue;
        };
        let at = node.start_position();
        errors.push(SyntaxError {
            line: one_based(at.row),
            column: one_based(at.column),
            message,
        });
    }
    errors
}

fn one_based(n: usize) -> u32 {
    u32::try_from(n).map_or(u32::MAX, |n| n.saturating_add(1))
}

/// `syntax error: ` and the first line of the node, cut to [`SNIPPET`] characters.
fn snippet(text: &str, node: tree_sitter::Node<'_>) -> String {
    let line: String = text
        .get(node.byte_range())
        .and_then(|t| t.lines().next())
        .unwrap_or_default()
        .trim()
        .chars()
        .take(SNIPPET)
        .collect();
    if line.is_empty() {
        "syntax error".to_owned()
    } else {
        format!("syntax error: `{line}`")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(language: Language, text: &str) -> Option<SyntaxError> {
        syntax_errors(language, text).into_iter().next()
    }

    #[test]
    fn valid_text_has_no_errors() {
        assert_eq!(
            syntax_errors(Language::Rust, "fn main() { let x = 1; }\n"),
            []
        );
        assert_eq!(
            syntax_errors(Language::Python, "def f(a):\n    return a\n"),
            []
        );
        assert_eq!(
            syntax_errors(Language::Bash, "if true; then\n  echo hi\nfi\n"),
            []
        );
        assert_eq!(syntax_errors(Language::TypeScript, "const x = 1;\n"), []);
    }

    #[test]
    fn a_missing_token_is_named() {
        let e = first(Language::Rust, "fn main() { let x = 1 }\n").unwrap();
        assert_eq!((e.line, e.column), (1, 22));
        assert_eq!(e.message, "missing `;`");
        let e = first(Language::Bash, "if true; then\n  echo hi\n").unwrap();
        assert_eq!(e.message, "missing `fi`");
        let e = first(Language::Python, "def f(:\n    pass\n").unwrap();
        assert_eq!(e.message, "missing `)`");
    }

    #[test]
    fn an_unclosed_brace_points_at_the_start_of_the_item() {
        let e = first(Language::Rust, "fn main() {\n    let x = 1;\n").unwrap();
        assert_eq!((e.line, e.column), (1, 1));
        assert!(
            e.message.starts_with("syntax error: `fn main() {"),
            "{}",
            e.message
        );
    }

    #[test]
    fn a_long_snippet_is_cut_to_80_characters() {
        let long = format!("fn main() {{ {} }} }}\n", "x".repeat(200));
        let errors = syntax_errors(Language::Rust, &long);
        let message = &errors.first().unwrap().message;
        assert!(
            message.chars().count() <= "syntax error: ``".len() + 80,
            "{message}"
        );
    }

    #[test]
    fn an_angle_bracket_cast_is_valid_typescript_but_not_tsx() {
        let text = "const x = <string>y;\n";
        assert_eq!(syntax_errors(Language::TypeScript, text), []);
        assert_ne!(syntax_errors(Language::Tsx, text), []);
    }

    #[test]
    fn jsx_is_valid_in_tsx() {
        let text = "const a = <div className=\"x\">hi</div>;\n";
        assert_eq!(syntax_errors(Language::Tsx, text), []);
    }

    #[test]
    fn a_nul_byte_gives_no_errors() {
        assert_eq!(
            syntax_errors(Language::Rust, "fn main() {}\n\0\nfn g() {}\n"),
            []
        );
    }
}
