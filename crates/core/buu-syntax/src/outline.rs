//! The symbols of a text: functions, types and the like, with their line ranges.

use crate::{Language, PARSE_LIMIT, parse};

/// A definition. Lines count from one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// `function`, `method`, `class`, `struct`, `enum`, `trait`, `interface`, `type`,
    /// `const`, `module` or `impl`.
    pub kind: &'static str,
    pub start_line: u32,
    pub end_line: u32,
    /// How many definitions enclose this one.
    pub depth: u32,
}

/// The symbols of `text`, in file order. `None` when the parse did not finish: the
/// grammar is not built, the text has a NUL byte or the parse passed [`PARSE_LIMIT`].
#[must_use]
pub fn outline(language: Language, text: &str) -> Option<Vec<Symbol>> {
    let tree = parse(language, text, PARSE_LIMIT)?;
    let mut symbols = Vec::new();
    // Each entry: a node, its depth, and whether its parent is a type that has members.
    let mut stack = vec![(tree.root_node(), 0u32, false)];
    while let Some((node, depth, member)) = stack.pop() {
        let mut next = (depth, member);
        if let Some(found) = symbol_of(language, node, member, text) {
            let range = range_node(node);
            symbols.push(Symbol {
                name: found.name,
                kind: found.kind,
                start_line: one_based(range.start_position().row),
                end_line: one_based(range.end_position().row),
                depth,
            });
            match found.holds {
                Some(members) => next = (depth.saturating_add(1), members),
                None => continue,
            }
        } else if is_body(language, node) {
            continue;
        }
        let mut cursor = node.walk();
        let children: Vec<_> = node.children(&mut cursor).collect();
        stack.extend(children.into_iter().rev().map(|c| (c, next.0, next.1)));
    }
    Some(symbols)
}

struct Found {
    name: String,
    kind: &'static str,
    /// `Some(members)` for a definition that holds other definitions. `members` is true
    /// when they are methods.
    holds: Option<bool>,
}

fn one_based(row: usize) -> u32 {
    u32::try_from(row).map_or(u32::MAX, |n| n.saturating_add(1))
}

/// The node whose lines belong to the symbol: a Python decorator is part of its definition.
fn range_node(node: tree_sitter::Node<'_>) -> tree_sitter::Node<'_> {
    match node.parent() {
        Some(p)
            if matches!(
                p.kind(),
                "decorated_definition" | "lexical_declaration" | "variable_declaration"
            ) =>
        {
            p
        }
        _ => node,
    }
}

/// A block of statements. A definition inside it is local, so the walk skips it.
fn is_body(language: Language, node: tree_sitter::Node<'_>) -> bool {
    matches!(language, Language::TypeScript | Language::Tsx) && node.kind() == "statement_block"
}

fn field_text(node: tree_sitter::Node<'_>, field: &str, text: &str) -> Option<String> {
    let child = node.child_by_field_name(field)?;
    text.get(child.byte_range()).map(str::to_owned)
}

fn symbol_of(
    language: Language,
    node: tree_sitter::Node<'_>,
    member: bool,
    text: &str,
) -> Option<Found> {
    let callable = if member { "method" } else { "function" };
    let (kind, holds, field) = match (language, node.kind()) {
        (
            Language::Rust
            | Language::Python
            | Language::Bash
            | Language::TypeScript
            | Language::Tsx,
            "function_item"
            | "function_signature_item"
            | "function_definition"
            | "function_declaration"
            | "generator_function_declaration",
        ) => (callable, None, "name"),
        (Language::Rust, "struct_item") => ("struct", None, "name"),
        (Language::Rust, "enum_item")
        | (Language::TypeScript | Language::Tsx, "enum_declaration") => ("enum", None, "name"),
        (Language::Rust, "trait_item") => ("trait", Some(true), "name"),
        (Language::Rust, "impl_item") => ("impl", Some(true), "type"),
        (Language::Rust, "mod_item")
        | (Language::TypeScript | Language::Tsx, "internal_module") => {
            ("module", Some(false), "name")
        }
        (Language::Rust, "const_item" | "static_item") => ("const", None, "name"),
        (Language::Rust, "type_item")
        | (Language::TypeScript | Language::Tsx, "type_alias_declaration") => {
            ("type", None, "name")
        }
        (Language::Python, "class_definition")
        | (
            Language::TypeScript | Language::Tsx,
            "class_declaration" | "abstract_class_declaration",
        ) => ("class", Some(true), "name"),
        (Language::TypeScript | Language::Tsx, "interface_declaration") => {
            ("interface", None, "name")
        }
        (Language::TypeScript | Language::Tsx, "method_definition") => ("method", None, "name"),
        (Language::TypeScript | Language::Tsx, "variable_declarator") => {
            let value = node.child_by_field_name("value")?;
            if !matches!(
                value.kind(),
                "arrow_function" | "function_expression" | "function" | "generator_function"
            ) {
                return None;
            }
            ("function", None, "name")
        }
        _ => return None,
    };
    Some(Found {
        name: field_text(node, field, text)?,
        kind,
        holds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(language: Language, text: &str) -> Vec<String> {
        outline(language, text)
            .unwrap()
            .iter()
            .map(|s| {
                format!(
                    "{}{}-{} {} {}",
                    "  ".repeat(s.depth as usize),
                    s.start_line,
                    s.end_line,
                    s.kind,
                    s.name
                )
            })
            .collect()
    }

    #[test]
    fn rust_symbols_nest_and_methods_differ_from_functions() {
        let text = "\
pub struct Config {
    a: u8,
}

impl Config {
    fn load() {}
    fn merge(&self) {
        fn inner() {}
    }
}

trait Shape {
    fn area(&self) -> f64;
}

enum Mode { A, B }
const MAX: u8 = 1;
type Id = u32;
mod util {
    pub fn helper() {}
}
fn main() {}
";
        assert_eq!(
            show(Language::Rust, text),
            [
                "1-3 struct Config",
                "5-10 impl Config",
                "  6-6 method load",
                "  7-9 method merge",
                "12-14 trait Shape",
                "  13-13 method area",
                "16-16 enum Mode",
                "17-17 const MAX",
                "18-18 type Id",
                "19-21 module util",
                "  20-20 function helper",
                "22-22 function main",
            ]
        );
    }

    #[test]
    fn rust_impl_of_a_trait_names_the_type() {
        let text = "impl Display for Config {\n    fn fmt(&self) {}\n}\n";
        assert_eq!(
            show(Language::Rust, text),
            ["1-3 impl Config", "  2-2 method fmt"]
        );
    }

    #[test]
    fn python_symbols() {
        let text = "\
def top(a):
    def inner():
        pass
    return a

@decorator
class Box:
    def method(self):
        pass
";
        assert_eq!(
            show(Language::Python, text),
            ["1-4 function top", "6-9 class Box", "  8-9 method method"]
        );
    }

    #[test]
    fn typescript_symbols() {
        let text = "\
export function add(a: number): number { return a; }
export const twice = (n: number) => n * 2;
const plain = 3;
interface Shape { area(): number }
type Id = string;
enum Mode { A, B }
class Box {
  open() {}
}
";
        assert_eq!(
            show(Language::TypeScript, text),
            [
                "1-1 function add",
                "2-2 function twice",
                "4-4 interface Shape",
                "5-5 type Id",
                "6-6 enum Mode",
                "7-9 class Box",
                "  8-8 method open",
            ]
        );
    }

    #[test]
    fn javascript_symbols_use_the_tsx_grammar() {
        let text = "function f() {}\nclass A { m() {} }\n";
        assert_eq!(
            show(Language::Tsx, text),
            ["1-1 function f", "2-2 class A", "  2-2 method m"]
        );
    }

    #[test]
    fn bash_functions() {
        let text = "build() {\n  echo hi\n}\nfunction clean {\n  rm -f x\n}\n";
        assert_eq!(
            show(Language::Bash, text),
            ["1-3 function build", "4-6 function clean"]
        );
    }

    #[test]
    fn a_text_with_errors_still_gives_the_symbols_that_parsed() {
        let symbols = outline(Language::Rust, "fn ok() {}\nfn broken( {\n").unwrap();
        assert!(symbols.iter().any(|s| s.name == "ok"));
    }

    #[test]
    fn no_outline_without_a_finished_parse() {
        assert!(outline(Language::Rust, "fn f() {}\n\0").is_none());
    }
}
