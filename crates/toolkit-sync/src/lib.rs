//! Code shared by the Dev Toolkit app and `toolkit-server`.
//!
//! Keeping it in one crate means the two can't disagree about what a message
//! looks like or who is allowed to do what. The change format and the conflict
//! rules (see `docs/team-server-plan.md`, section 7) will live here too.

pub mod api;
pub mod role;

pub use role::Role;

/// Bumped when the server's API changes in a way older apps can't handle.
/// The app reads it from `GET /health` before signing in.
pub const API_VERSION: u32 = 1;
