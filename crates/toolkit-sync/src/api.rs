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

/// The body of every error response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
}
