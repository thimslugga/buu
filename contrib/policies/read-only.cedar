// Read-only: the agent can look, plan and delegate. It cannot change a file or
// run a command.
//
//   buu --policy contrib/policies/read-only.cedar -p "review src/driver.rs"
//
// A call runs only when a rule permits it, so `write`, `edit` and `shell` need no
// rule of their own to be denied. A helper agent and a Monty program go through
// this policy for each call they make.

permit (
    principal,
    action in [
        Action::"read",
        Action::"todo_write",
        Action::"subagent",
        Action::"programmatic_tool_caller"
    ],
    resource
);
