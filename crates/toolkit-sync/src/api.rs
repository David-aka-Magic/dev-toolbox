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
    /// Whether the server has mail settings, so invites can be sent by email.
    /// False from servers older than that.
    #[serde(default)]
    pub can_email: bool,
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
    /// The username of whoever made the row's latest change, if the server
    /// knows: not for a row from before it kept that, or whose account is gone.
    /// The app asks before running a saved command someone else changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_by: Option<String>,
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

/// `GET /api/sync/history`'s query: `?project_id=...&kind=gantt_tasks&id=...`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryQuery {
    pub project_id: String,
    pub kind: String,
    pub id: String,
}

/// The most history entries one answer holds, newest first.
pub const MAX_HISTORY: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryResponse {
    /// The row's changes in this project, newest first: at most [`MAX_HISTORY`].
    /// Empty for a row the project has never had.
    pub entries: Vec<crate::HistoryEntry>,
    /// True when there were older ones than these.
    pub more: bool,
}

// ---------- Shared projects, invites and members ----------

/// `POST /api/projects`: puts a project on the server to share it. The person
/// who sends it becomes its owner.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateProjectRequest {
    /// The app's own ID for the project, so it keeps it once it's shared.
    pub id: String,
    pub name: String,
}

/// A shared project as one of its members sees it. Personal spaces aren't
/// listed: they belong to one person and can't be shared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    /// The role of the person asking.
    pub role: crate::Role,
    pub member_count: i64,
    pub created_at: DateTime<Utc>,
    /// The other members who are online now (see `ONLINE_WITHIN_SECS`), by username.
    #[serde(default)]
    pub online: Vec<String>,
}

/// Someone counts as online while their app has used the server this recently.
/// The app syncs at least every 30 seconds while it's open.
pub const ONLINE_WITHIN_SECS: i64 = 120;

/// `POST /api/projects/{id}/invites`: a new invite code, for owners.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateInviteRequest {
    /// Editor or viewer. To make someone an owner, invite them, then change their role.
    pub role: crate::Role,
    /// Sends the code to this address too, from the server's mail settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// The server's address as the inviter's app reaches it, for the email to
    /// give. The server's own `PUBLIC_URL` setting comes first, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_url: Option<String>,
}

/// `POST /api/projects/{id}/invites/{invite_id}/resend`: emails an invite again,
/// with a new code that works for another [`INVITE_DAYS`] days. The old code stops working.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResendInviteRequest {
    /// As in [`CreateInviteRequest::server_url`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_url: Option<String>,
}

/// `POST /api/admin/test-email`: the server's admin checking its mail settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestEmailRequest {
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_url: Option<String>,
}

/// How many invite emails one account can send in an hour, so a stolen
/// sign-in can't turn the host's mail account into a spam sender.
pub const MAX_EMAILS_PER_HOUR: i64 = 20;

/// An invite that hasn't been used and hasn't run out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InviteInfo {
    pub id: Uuid,
    pub role: crate::Role,
    /// The username of whoever made it, if they still have an account.
    pub created_by: Option<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// Where it was emailed, for an invite sent by email.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// When it was last emailed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emailed_at: Option<DateTime<Utc>>,
}

/// The answer to making an invite. The code is shown this once: the server
/// keeps only a hash of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteCreated {
    /// Such as `K7QF-M2XP-9RTD`. Works once, for [`INVITE_DAYS`] days.
    pub code: String,
    pub invite: InviteInfo,
}

/// How long an invite code works for, if nobody uses it first.
pub const INVITE_DAYS: i64 = 7;

/// `POST /api/invites/check`, `POST /api/invites/accept`: an invite code, sent
/// in the body so it doesn't end up in logs of addresses.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteCodeRequest {
    pub code: String,
}

/// What an invite code is for, so the app can ask "Join Launch as an editor?"
/// before using it. Doesn't need signing in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvitePreview {
    pub project_id: String,
    pub project_name: String,
    pub role: crate::Role,
    pub invited_by: Option<String>,
    pub expires_at: DateTime<Utc>,
}

/// `POST /api/invites/signup`: makes an account with an invite code and joins
/// its project, for someone who hasn't got an account on this server yet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteSignupRequest {
    pub code: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteSignupResponse {
    pub session: SessionResponse,
    pub project: ProjectInfo,
}

/// `GET /api/projects/{id}/members`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemberInfo {
    pub user_id: Uuid,
    pub username: String,
    pub role: crate::Role,
    pub joined_at: DateTime<Utc>,
    /// When their app last used the server, on any of their computers.
    #[serde(default)]
    pub last_seen: Option<DateTime<Utc>>,
    /// Whether that was within `ONLINE_WITHIN_SECS`, by the server's clock.
    #[serde(default)]
    pub online: bool,
}

/// `PUT /api/projects/{id}/members/{user_id}`: gives a member another role, for owners.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeRoleRequest {
    pub role: crate::Role,
}

/// The body of every error response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
}

/// What an export file says it is, so a file of another kind is refused.
pub const EXPORT_FORMAT: &str = "dev-toolkit-project";
/// The export file's layout. A newer one is refused by an older server.
pub const EXPORT_VERSION: u32 = 1;
/// The most rows one export can hold.
pub const MAX_EXPORT_ITEMS: usize = 200_000;

/// `GET /api/projects/{id}/export`, for owners: everything in a shared project,
/// to put it on another server with `POST /api/projects/import`. Its rows go as
/// the server has them, with their versions, conflict stamps and deletions, so
/// apps that move to the new server keep syncing them as before. People can't
/// be moved: accounts belong to a server, so the importer becomes the owner and
/// invites the others again. `members` says who they were.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectExport {
    /// Always [`EXPORT_FORMAT`].
    pub format: String,
    /// [`EXPORT_VERSION`] when it was written.
    pub version: u32,
    pub exported_at: DateTime<Utc>,
    pub project: ExportedProject,
    pub members: Vec<ExportedMember>,
    pub items: Vec<ExportedItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportedProject {
    pub id: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
}

/// Someone who was in the project on the server it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportedMember {
    pub username: String,
    pub role: crate::Role,
}

/// A row as the server had it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportedItem {
    pub kind: String,
    pub id: String,
    #[serde(flatten)]
    pub item: crate::Item,
}

// ---------- Live updates ----------

/// What the server says over the WebSocket at `GET /api/live`. Each is a JSON
/// text message, like `{"type":"changed","project_id":"..."}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveMessage {
    /// Someone else's changes to the project were saved: pull it. The changes
    /// themselves come by `GET /api/sync/pull`, as always.
    Changed { project_id: String },
    /// Who has which of the project's Vault notes open now, sent when that
    /// changes and when connecting. The whole list for the project each time.
    Presence { project_id: String, notes: Vec<NoteViewers> },
}

/// The people who have one note open, by username, each once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteViewers {
    /// The note's row ID in `vault_notes`, which is the same on every computer.
    pub note_id: String,
    pub usernames: Vec<String>,
}

/// What the app says over the WebSocket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveRequest {
    /// The notes open on this computer now, replacing what it said before.
    Open { notes: Vec<OpenNote> },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OpenNote {
    pub project_id: String,
    pub note_id: String,
}

/// The most open notes one connection is listened to about.
pub const MAX_OPEN_NOTES: usize = 50;
