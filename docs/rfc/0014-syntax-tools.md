---
id: "0014"
title: "give the model tree-sitter tools and a syntax check"
status: approved
date: "2026-12-15"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as the `outline`, `find_symbol` and `get_symbol` tools and the syntax check."
tags: ["tools", "syntax"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0014: give the model tree-sitter tools and a syntax check

## Summary

buu reads source files with tree-sitter. The read-only tool `outline` lists the symbols of a file, `find_symbol` finds the definitions of a name in the project, and `get_symbol` returns the source of one definition. After a `write` or an `edit`, buu also adds the syntax errors of that file to the tool result. The check never blocks a write. The model then fixes a broken file in the same turn, with no language server set up.

The change adds a crate, `crates/core/buu-syntax`, with grammars for Rust, Python, TypeScript with JavaScript, and Bash.

## Context and problem statement

RFC-0010 adds diagnostics from language servers. It needs a server in the user configuration for each language, and a slow server such as `rust-analyzer` can answer `not ready` after the two-second wait. If a model breaks the syntax of a file, the first sign is the result of a build.

To find a function, the model runs `grep` and reads whole files with `read`. If the model needs one function from a large file, it still pays for the whole file. RFC-0010 lists navigation as a non-goal, so nothing covers this.

## Goals and non-goals

Goals:

- After a `write` or an `edit` of a supported file, the tool result lists the syntax errors, with line and column.
- `outline` gives the symbols of one file with their line ranges. The model then calls `read` for only those lines.
- `find_symbol` finds where a name is defined, in one file or in the project.
- `get_symbol` returns the text of one definition, so the model does not read the whole file.
- The feature works without setup and does not start a process.
- A file that does not parse, is too large or has no grammar never blocks the agent.
- A grammar that reports valid code as an error never makes a file impossible to save.

Non-goals:

- Semantic answers: types, references, imports and renames. A language server does that, and RFC-0010 owns the connection to it.
- Edits through the parse tree.
- Grammars that the user loads at run time. buu has no stable ABI for that.
- Languages beyond the four. Each one is a small later change.
- A search index. `find_symbol` reads files on each call.

## Proposed solution

### Behavior

1. `outline` takes `path`. It returns one line for each symbol, indented by depth:

   ```text
   src/app.rs (rust)
   12-40  struct Config
   42-90  impl Config
     44-60  fn load
     62-90  fn merge
   ```

   The symbols are functions, methods, types, traits, enums, constants, classes and modules. The list has at most 200 lines, with a line that counts the rest. The optional `kind` argument keeps one kind of symbol.

2. `find_symbol` takes `name` and an optional `path`, a file or a directory. The default is the working directory. It returns the definitions whose name equals `name`, as `path:line kind name`, at most 50. The search follows `.gitignore`, `.ignore` and the global ignore file, also outside a git repository. It skips hidden directories, files over 1 MiB, and each path that `protect` covers.

3. `get_symbol` takes `name` and an optional `path`, with the same search rules as `find_symbol`. For each of at most five matches it returns a header `path:start-end` and the source text with line numbers. The reply has at most 200 lines, with a line that counts the rest.

4. After a successful `write` or `edit` of a file with a grammar, buu parses the new text. For each error node and each missing node it adds one line, at most 10, with a count of the rest:

   ```text
   Syntax errors (tree-sitter):
   src/app.rs:12:5 missing `;`
   src/app.rs:30:1 syntax error: `}`
   ```

   For a missing node, the line names the token that the grammar expected. For an error node, it shows the first 80 characters of the first line. The report for an unclosed brace points at the start of the unclosed item, and the end of the file is not the position.

   The block ends with the line `If the code is valid, ignore this: the parser can misread rare syntax.`, because the measurements below found valid code that the grammars reject.

   A file without errors leaves the tool result as it is. The check runs after the write, and it never refuses or changes a write.

5. When the file already had syntax errors before the `write` or `edit`, the heading becomes `Syntax errors (tree-sitter), present before this edit:`. A hook before the call parses the file on disk for this, so the edit is not blamed for old errors.

6. Text with a NUL byte is not checked, because tree-sitter reads a NUL byte as the end of the input and reports errors that are not in the file.

7. The outputs use the line numbers of `read`, which count from one.

8. The tools run without an approval, as `read` does. They also work for helper agents and in each mode, because they are in the driver.

9. A new configuration key, `syntax`, is a boolean and its default is `true`. `syntax = false` removes the three tools and the check. The sidebar shows nothing for it.

10. In `--sandbox` mode nothing changes. The parse runs inside the buu process and reads the files that the tools name.

### Design

`crates/core/buu-syntax` has no Strands type and no tokio. It depends on `tree-sitter` and the four grammar crates. Each grammar is a Cargo feature (`rust`, `python`, `typescript`, `bash`), and all four are on by default. A build for a smaller binary turns some off. The features pass through `buu-agent` and `buu-cli`. A path whose grammar is not built is skipped.

```rust
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Tsx,
    Bash,
}

pub struct Symbol {
    pub name: String,
    pub kind: &'static str,
    pub start_line: u32,
    pub end_line: u32,
    pub depth: u32,
}

pub struct SyntaxError {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

impl Language {
    /// `ts`, `mts` and `cts` use the TypeScript grammar. `tsx`, `jsx`, `js`, `mjs`
    /// and `cjs` use the TSX grammar, which also reads JSX.
    pub fn for_path(path: &Path) -> Option<Self>;
}
pub fn outline(language: Language, text: &str) -> Vec<Symbol>;
pub fn syntax_errors(language: Language, text: &str) -> Vec<SyntaxError>;
```

- A match on the node kinds of each grammar names the symbols, and a test for each language parses a fixed sample.
- A parse ends after 100 milliseconds, through the progress callback of `ParseOptions`. For such a file the check returns an empty list, and `outline` reports the stop.
- A `.ts` file uses the TypeScript grammar and never the TSX grammar. The TSX grammar reads `<T>value` as JSX and reports an error for valid TypeScript.
- `crates/buu-agent/src/syntax.rs` has an `Extension`. Its plugin adds an async `AfterToolCallEvent` hook for `write` and `edit`, and its `get_tools` gives `outline`, `find_symbol` and `get_symbol`. Each of these tool names joins `NO_APPROVAL_TOOLS`.
- A `BeforeToolCallEvent` hook records whether the file on disk had errors. The `AfterToolCallEvent` hook only appends a text block. It does not read the text of other hooks, so the order of hooks does not matter, as `AGENTS.md` requires.
- `find_symbol` and `get_symbol` walk the tree with `ignore::WalkBuilder`, in `crates/buu-agent/src/syntax.rs`.
- A path goes through `Protect::is_protected` before the file is read. Paths resolve against the working directory, as in `lsp.rs`.
- `Config` gets `syntax: bool`. A row in `KEYS` makes it visible in `/config`. The key applies at the next start.
- The dependency order does not change: `buu-syntax` sits at the level of `buu-lsp`, and only `buu-agent` depends on it.

### Tasks for the worker

1. Add `tree-sitter` 0.27.3, `tree-sitter-rust` 0.24.2, `tree-sitter-python` 0.25.0, `tree-sitter-typescript` 0.23.2, `tree-sitter-bash` 0.25.1 and `ignore` 0.4.35 to the workspace. A probe crate resolved and built these versions together, and `cargo deny check` passed for its dependencies. Repeat both checks in the workspace.
2. Before the crate, write tests for `buu-syntax`. Give each language one sample for its outline and one sample with a syntax error. Add a TypeScript sample with a `<T>value` cast, a TSX sample with JSX, and a text with a NUL byte. Make sure that they fail, then write the crate.
3. Add `syntax` to `Config` and to `KEYS`, with tests.
4. Write `crates/buu-agent/src/syntax.rs` with tests that use `MockModel` and a project under `target/`. Connect it in `crates/buu-cli/src/main.rs`.
5. Before a grammar is on by default, parse a real corpus with it and count the errors. For Rust, Python and Bash use the files of this repository. For TypeScript use a checkout of an open project. Any error on valid code leaves that grammar off until the cause is known. Record the counts in the RFC.
6. Update `docs/INTERFACES.md` (tools, key), `docs/ARCHITECTURE.md`, the module table in `docs/DEVELOPMENT.md`, `docs/findings.md` and `README.md`.
7. Run `just startup` before and after, and record both numbers. Run `just check`.

These rules from `AGENTS.md` apply:

- A crate in `crates/core/` has no Strands type.
- Start each integration test file with `#![cfg(test)]`.
- Tests run offline.

### Acceptance checks

- `write` of a Rust file with an unclosed brace returns `Syntax errors (tree-sitter)` with the line, and the file is written.
- `write` of a valid file leaves the result as it is.
- An `edit` of a file that was already broken returns the heading with `present before this edit`.
- A valid `.ts` file with a `<T>value` cast and a valid `.tsx` file with JSX return no errors.
- A file with a NUL byte returns no errors.
- `get_symbol` on a function returns its source with line numbers and the range in the header.
- `outline` on a sample file lists each function with its range, and the model reads only that range.
- `find_symbol` finds a definition in a nested directory and skips an ignored directory and a protected path.
- `syntax = false` removes both tools and the check.
- `just startup` stays within the noise that the plan records.

## Impact and migration

The feature is on by default. A user who does not want it sets `syntax = false`. The release binary grows by about 5.9 MB, from 45.5 MB to 51.4 MB, for the four parsers.

## Drawbacks

- Each grammar builds C code. A build needs a C compiler, and the `Containerfile` already installs one.
- The binary grows and the build takes longer.
- A tree-sitter parse recovers from errors, so the error text is coarse. It gives a node and a position without a cause. When a language server is ready, it gives better messages.
- A grammar can report valid code as an error. The check only informs the model and never blocks, and the last line of the block says so.
- If a grammar changes, the queries need care. The pinned versions and the per-language tests limit that.

## Alternatives considered

- Only the language server of RFC-0010, with navigation added. It gives better answers, but it needs setup for each language, and it fails while a server starts.
- Regular expressions for symbols. They need nothing new to build, but they break on nested and multi-line definitions.
- `ctags` as a tool. It is an external program that users must install.
- Run a build after each edit. It is exact for compile errors, but it costs an approval and time on every edit.

## Supporting materials

A probe crate outside the workspace built the five versions of task 1 together and ran them on samples. Results:

- `<string>y` is valid with the TypeScript grammar and an error with the TSX grammar. JSX is the reverse. JavaScript with private fields and generators is valid with both.
- An unclosed Rust function gives one error node at the start of the function. A missing semicolon gives a missing node for `;`. A Python call with a missing `)` and a Bash `if` without `fi` each give a missing node for the closing token.
- A NUL byte in a Rust file gives errors at a line that has no fault.
- `ParseOptions` with a progress callback stops a parse of 4 MB of Rust after the limit, and `parse` then returns no tree.

The corpus run of task 5 parsed real files with the grammars. The files of this repository gave no error (77 files, of which 52 Rust, 19 Python and 6 Bash). Files from other projects, without test fixtures, gave these counts:

| Language           | Files | With errors on valid code |
| ------------------ | ----- | ------------------------- |
| Rust               | 2354  | 13                        |
| Python             | 986   | 1                         |
| Bash               | 93    | 3                         |
| TypeScript         | 211   | 1                         |
| TSX and JavaScript | 325   | 0                         |

The errors come from the grammars. Rust fails on a `$` variable in some `macro_rules!` bodies, a unit struct with a `where` clause and a trailing `+` in a list of trait bounds. Bash fails on `$((10#$x))` and one here-document. TypeScript fails on a type import such as `import("zod").ZodType<I>`, and Python on syntax that its grammar does not know. Files that the Python project keeps as invalid or new-syntax test cases give many errors, and they are left out of the table.

The startup test of this repository does not load the extension. At the base commit it measured a first run of 16.1 to 16.5 ms and a median of 10.8 to 10.9 ms. With the change it measured 18.3 to 19.9 ms and 11.7 ms. The change also holds the rig work that is not committed yet, so the difference is not only the grammars.

## Open questions

- If a language server of RFC-0010 also handles the file, does buu show the syntax block? The proposal says yes, because a server can answer `not ready`. Reviewers can decide to hide it after the server answered.
- Does `outline` take a line range, to outline one class only?

## Decision

The proposal is approved and built in commit `ff25009`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- Follow-up: tests that `syntax = false` removes the tools and the check, and tests for the output limits and the 1 MiB skip.
- `search()` stops without a notice after 5,000 files.

## References

- [RFC-0010](0010-lsp-diagnostics.md), diagnostics from language servers.
- `crates/buu-agent/src/lsp.rs`, the extension that this one follows.
- `crates/buu-agent/src/protect.rs`, the path rule.
