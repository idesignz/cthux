//! `rlyehd` as a library: the binary in `main.rs` uses it, and the tests
//! reach the agent adapters through it.

pub mod agent;
pub mod api;
pub mod asked;
pub mod authority;
pub mod brief_work;
pub mod briefs;
mod children;
pub mod clashes;
pub mod dialogs;
pub mod end;
mod headline;
pub mod issues;
mod linear_setup;
pub mod messages;
pub mod pulls;
pub mod question;
pub mod registry;
pub mod restart;
pub mod restore;
pub mod scrollback;
pub mod shell_integration;
pub mod spawn;
pub mod store;
mod sub_briefs;
pub mod tools;
pub mod trial;
pub mod workspaces;
pub mod writer;
