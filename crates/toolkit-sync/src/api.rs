//! The JSON bodies of `toolkit-server`'s HTTP API.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// `GET /health`: whether the server is up, and whether it still needs its first admin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    /// The server program's version, such as "0.1.0".
    pub version: String,
    /// See [`crate::API_VERSION`].
    pub api_version: u32,
    /// True until the first admin account has been made with `POST /api/setup`.
    pub needs_setup: bool,
}

/// `POST /api/setup`: makes the first account, which is the server's admin.
/// Only works while the server has no accounts at all.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupRequest {
    /// The one-time code the server prints in its log when it starts with no accounts.
    pub setup_code: String,
    pub username: String,
    pub password: String,
    /// Shown in the list of signed-in devices, such as "Desktop PC".
    #[serde(default)]
    pub device_name: Option<String>,
}

/// `POST /api/auth/login`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub device_name: Option<String>,
}

/// The answer to a successful setup or login.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionResponse {
    /// Sent back as `Authorization: Bearer <token>`. The app keeps it in
    /// Windows Credential Manager. The server only stores a hash of it.
    pub token: String,
    pub expires_at: DateTime<Utc>,
    pub user: UserInfo,
}

/// `GET /api/me`, and part of [`SessionResponse`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: Uuid,
    pub username: String,
    /// Runs the server: makes accounts and sees every project. Separate from
    /// a project's owner role.
    pub is_admin: bool,
    /// The hidden project that only this user belongs to, which syncs their
    /// own data between their computers. Project IDs are text, like the app's,
    /// so a project keeps its ID when it's shared.
    pub personal_project_id: String,
}

/// `POST /api/sync/push`: changes to rows of one project, applied in order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushRequest {
    pub project_id: String,
    /// At most [`MAX_PUSH`] at once.
    pub changes: Vec<crate::Change>,
}

/// The most changes one push may hold. Send more in several pushes.
pub const MAX_PUSH: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushResponse {
    /// One for each change, in the same order.
    pub results: Vec<PushResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushResult {
    pub kind: String,
    pub id: String,
    /// The server's copy of the row after the change, which is what the app
    /// should now have. It differs from what the app sent when part of the
    /// change lost a conflict. `None` when a row the server never had was deleted.
    pub item: Option<SyncedItem>,
    /// What lost a conflict, the app's own values or the server's.
    pub overruled: Vec<crate::Overruled>,
}

/// A row as the server has it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncedItem {
    pub kind: String,
    pub id: String,
    pub version: i64,
    pub fields: crate::Fields,
    pub deleted: bool,
    /// Where this row's latest change is in the project's order of changes.
    /// Pull with `after` set to the highest one seen to get what's newer.
    /// Don't move that mark on from a push's results: a push doesn't bring
    /// other people's changes, so it would skip them.
    pub seq: i64,
}

/// `GET /api/sync/pull`'s query: `?project_id=...&after=0&limit=500`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullQuery {
    pub project_id: String,
    /// The highest `seq` already had. 0 for everything.
    #[serde(default)]
    pub after: i64,
    /// How many rows at most, up to 1000. 500 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullResponse {
    /// Rows changed after `after`, oldest change first, deleted ones too.
    pub items: Vec<SyncedItem>,
    /// What to send as `after` next time.
    pub next_after: i64,
    /// True when there were more than `limit`: pull again straight away.
    pub more: bool,
}

/// The body of every error response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
}
