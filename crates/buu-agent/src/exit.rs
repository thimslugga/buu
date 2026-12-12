//! Exit codes of the front ends. Stable: scripts may rely on them.

pub const OK: i32 = 0;
/// The agent run failed.
pub const AGENT_ERROR: i32 = 1;
/// Bad command line.
pub const USAGE: i32 = 2;
/// Config or start-up failure.
pub const SETUP: i32 = 3;
/// Cancelled by the user.
pub const CANCELLED: i32 = 130;
