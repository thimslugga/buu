# Extending buu

## Helper agents and Monty programs

Besides `read`, `write`, `edit` and `shell`, the model has these tools:

- `subagent` hands a task to a helper agent with its own context. The helper works in
  the background while the main agent goes on, and its answer arrives as the result of
  the call. The helper has the same tools as the main agent.
- `programmatic_tool_caller` runs Python that the model writes, in the
  [Monty](https://github.com/pydantic/monty) interpreter. The code calls the other tools
  as functions, and only what it prints comes back. The interpreter has no file, network
  or process access of its own.
- `todo_write` keeps a to-do list for work that takes several steps. The sidebar shows
  the list, and the model sees it again every ten model calls. The list is saved with
  the session. buu doesn't ask before the model changes it.

Approvals, protected paths, the shell sandbox and the Cedar policy apply to every call a
helper or a program makes. buu doesn't ask before it starts a helper or a program.

Monty runs inside the buu process unless a `monty` worker is on the `PATH` (or `MONTY_BIN`
names one). A worker gives crash isolation and a hard memory limit. Install it with
`cargo install monty-runtime --version 1.5.0 --locked`.

Limits: the sidebar counts the tokens of the main agent only, not those of its helpers.
When more than one helper starts at the same moment, a call can show under the wrong helper.

## Extensions

A compiled-in extension is a Rust type with the `buu::Extension` trait (tools
and SDK plugins). Add it to `DriverOptions::extensions`. To extend buu without
recompiling, use [command-line tools](#command-line-tools), MCP servers, skills, or prompt templates.

### Command-line tools

A command-line tool is an external program buu can call. Describe each program
in a TOML file under `~/.config/buu/tools/` or pass its directory with `--tools <dir>`.

```toml
name = "word_count"
description = "Count the words in some text."
command = "./word_count.sh"      # "./" paths are relative to this file
args = []
timeout_secs = 30                # 1 to 600

[input_schema]                   # JSON Schema, written as TOML
type = "object"
required = ["text"]
[input_schema.properties.text]
type = "string"
```

The program gets the tool input as JSON on stdin and prints its answer on
stdout (64 KiB kept). A non-zero exit becomes a tool error that includes stderr.
buu warns about invalid definitions and reserves the built-in tool names.
Command-line tools need approval and run outside the shell sandbox.
Only install programs you trust.

## Syntax tools

buu reads Rust, Python, TypeScript, JavaScript and Bash files with tree-sitter, inside its own
process and without setup. These tools run without an approval:

- `outline` lists the symbols of a file with their line ranges. The model then reads
  only the range that it needs.
- `find_symbol` finds where a name is defined, in one file or in the project.
- `get_symbol` returns the source of a definition, with line numbers.

A search follows `.gitignore` and skips a path that `protect` covers and a file over 1 MiB.
After a `write` or an `edit`, buu also adds the syntax errors of the file to the result,
at most 10. The model can then fix a broken file in the same turn. The parser misreads
some rare valid syntax. The last line of the block tells the model to ignore it for
valid code. The check never blocks
or changes a write. If the file already had errors before the edit, the heading says
`present before this edit`. A parse that takes more than 100 milliseconds is skipped.
`syntax = false` in `config.toml` turns the tools and the check off.

A grammar is a Cargo feature (`syntax-rust`, `syntax-python`, `syntax-typescript` and
`syntax-bash`), and all four are on by default. To build a smaller binary, run
`cargo build --release --no-default-features` with the features that you want.

## Language servers

buu can start language servers and add their findings to the result of `write` and
`edit`. The model then sees a type error or a lint finding in the same step. buu starts
only the servers that you list in `config.toml` or in an agent profile. A project file
cannot name a program to start:

```toml
[lsp.ruff]
command = "ruff"
args = ["server"]
language = "python"
extensions = ["py", "pyi"]
```

[`contrib/lsp`](../contrib/lsp) has a file for each language, with a table for `ruff`, `bash-language-server`,
`rust-analyzer`, `typescript-language-server`, `rumdl` and `ryl`. A server starts at the
first `write` or `edit` of a file with one of its extensions, with the working
directory as its root. After the change, buu waits up to two seconds for the
diagnostics of that file and adds the errors and warnings to the tool result, errors
first, at most 20 lines. For a file without findings the result stays as it was. When
the server is not ready in time, the result says so, and the `lsp_diagnostics` tool
gives the latest findings later. The tool runs without an approval. The sidebar lists
the servers that run. A server that does not start or that exits gives one notice, and
buu does not start it again in the session. With the sandbox on, each server runs in
bubblewrap. A path that `protect` covers does not go to a server. A server is a
program with your rights and some servers run project code, so list only servers that
you trust.

## Limitations

- Compiled Rust extensions cannot be loaded from disk (use command-line tools or MCP).
