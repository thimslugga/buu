// Work on a Rust project: edit the source, run cargo, look at git.
//
//   buu --policy contrib/policies/cargo-project.cedar
//
// The tool input is in `context.input`. `path` is absolute, so the rules match a
// directory name anywhere in it.

permit (
    principal,
    action in [Action::"read", Action::"todo_write", Action::"subagent"],
    resource
);

// Edits stay in the source, test and doc trees.
permit (
    principal,
    action in [Action::"write", Action::"edit"],
    resource
)
when
{
    context.input.path like "*/src/*" ||
    context.input.path like "*/tests/*" ||
    context.input.path like "*/docs/*"
};

// The policy sees the path as the model wrote it. Without this rule,
// `/project/src/../.git/config` would pass as a path under `src`.
forbid (
    principal,
    action in [Action::"write", Action::"edit"],
    resource
)
when { context.input.path like "*..*" };

// Shell: cargo, and the git commands that only read.
permit (
    principal,
    action == Action::"shell",
    resource
)
when
{
    context.input.command like "cargo *" ||
    context.input.command like "git status*" ||
    context.input.command like "git diff*" ||
    context.input.command like "git log*"
};

// `like "cargo *"` checks only how the command starts. This rule refuses the
// characters that add a second command or send output to a file, such as
// `cargo test; rm -rf ~`.
forbid (
    principal,
    action == Action::"shell",
    resource
)
when
{
    context.input.command like "*;*" ||
    context.input.command like "*&*" ||
    context.input.command like "*|*" ||
    context.input.command like "*>*" ||
    context.input.command like "*<*" ||
    context.input.command like "*`*" ||
    context.input.command like "*$(*" ||
    context.input.command like "*\n*"
};

// A limit to know about: cargo runs the project's own build scripts and tests.
// This policy limits which commands the agent starts, not what those commands do.
// Add `--sandbox` to confine them.
