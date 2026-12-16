//! Code shared by the Dev Toolkit app and `toolkit-server`.
//!
//! Keeping it in one crate means the two can't disagree about what a message
//! looks like, who is allowed to do what, or how a conflict is decided.
//! See `docs/team-server-plan.md`, section 7.

pub mod api;
pub mod change;
pub mod history;
pub mod merge;
pub mod role;

pub use change::{Change, Fields, Item, Op, Stamp};
pub use history::{replay, HistoryEntry, Logged};
pub use merge::{apply, changed_fields, Outcome, Overruled, Refused, Side};
pub use role::Role;

/// Bumped when the server's API changes in a way older apps can't handle.
/// The app reads it from `GET /health` before signing in.
pub const API_VERSION: u32 = 1;
