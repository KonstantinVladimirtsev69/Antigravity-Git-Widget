//! Core Git operations, repository scanner, and safety guards for git-widget.

pub mod branches;
pub mod clone;
pub mod clone_progress;
pub mod clone_validation;
pub mod conflict;
pub mod diff;
pub mod diff_parser;
pub mod error;
pub mod git_cli;
pub mod github;
pub mod github_oauth;
pub mod github_prs;
pub mod graph;
pub mod integrate;
pub mod notifications;
pub mod ops;
pub mod remote_focus;
pub mod safety;
pub mod scanner;
pub mod stash;
pub mod status;
pub mod status_parser;
pub mod sync;
pub mod updater;
pub mod validation;
pub mod win_job;
pub mod worktrees;

pub use error::{CoreError, Result};

/// Returns crate version.
pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
