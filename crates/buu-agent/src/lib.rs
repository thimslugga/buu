//! The buu agent: the driver on the Strands harness, the service that front ends
//! talk to, and the extensions. This is the only crate that names Strands types.

pub mod aside;
pub mod chatgpt;
pub mod cli_tools;
mod dogwood;
pub mod driver;
pub mod exit;
pub mod export;
pub mod extension;
pub mod lsp;
pub mod models;
pub mod ponytail;
pub mod protect;
pub mod sandbox;
pub mod service;
pub mod syntax;
pub mod web;

pub use driver::{
    AgentDriver, Approval, ApprovalRequest, DriverOptions, HistoryItem, Todo, TodoStatus, UiEvent,
};
pub use extension::Extension;
