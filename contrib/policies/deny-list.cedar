// Deny list: every call is allowed except the ones named here.
//
//   buu --policy contrib/policies/deny-list.cedar
//
// A `forbid` rule wins over every `permit` rule. In the interactive UI buu still
// asks you about each `write`, `edit` and `shell` call that gets through. In print
// and JSON mode nobody is asked, and this policy lets those calls run.

permit (principal, action, resource);

// Commands that are hard to undo, or that reach outside the project.
forbid (
    principal,
    action == Action::"shell",
    resource
)
when
{
    context.input.command like "*sudo *" ||
    context.input.command like "*rm -rf*" ||
    context.input.command like "*rm -fr*" ||
    context.input.command like "*git push*" ||
    context.input.command like "*git reset --hard*" ||
    context.input.command like "*git clean*"
};

// Files the agent leaves alone: git's own data, the CI workflows and lock files.
forbid (
    principal,
    action in [Action::"write", Action::"edit"],
    resource
)
when
{
    context.input.path like "*/.git/*" ||
    context.input.path like "*/.github/workflows/*" ||
    context.input.path like "*.lock"
};

// A limit to know about: these rules match the text of a command, and the same
// effect can be spelled in other ways (`rm -r -f`, a script file). The list stops
// accidents. `--sandbox` and the `protect` list are what hold against a command
// that is written to get around it.
