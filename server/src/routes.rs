//! The HTTP API. Every body is JSON; the shapes are in `toolkit_sync::api`.

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{DefaultBodyLimit, State};
use axum::response::Response;
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use toolkit_sync::api::{
    ChangeRoleRequest, CreateInviteRequest, CreateProjectRequest, HealthResponse, HistoryQuery, HistoryResponse, InviteCodeRequest, InviteCreated, InviteInfo,
    InvitePreview, InviteSignupRequest, InviteSignupResponse, LoginRequest, ResendInviteRequest, TestEmailRequest, MemberInfo, ProjectExport, ProjectInfo, PullQuery, PullResponse,
    PushRequest, PushResponse, SessionResponse, SetupRequest, UserInfo,
};
use toolkit_sync::API_VERSION;

use crate::accounts::{create_user, get_user};
use crate::auth::{
    check_new_password, create_session, hash_password, normalize_username, same_code, verify_password, AuthUser,
};
use crate::error::{AppError, Body, Path, Query};
use crate::state::AppState;
use crate::{mail, sharing, sync};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/setup", post(setup))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/me", get(me))
        .route("/api/sync/push", post(push).layer(DefaultBodyLimit::max(PUSH_LIMIT)))
        .route("/api/sync/pull", get(pull))
        .route("/api/sync/history", get(history))
        .route("/api/live", get(live))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/import", post(import_project).layer(DefaultBodyLimit::max(IMPORT_LIMIT)))
        .route("/api/projects/{id}", delete(delete_project))
        .route("/api/projects/{id}/export", get(export_project))
        .route("/api/projects/{id}/invites", get(list_invites).post(create_invite))
        .route("/api/projects/{id}/invites/{invite_id}", delete(cancel_invite))
        .route("/api/projects/{id}/invites/{invite_id}/resend", post(resend_invite))
        .route("/api/admin/test-email", post(test_email))
        .route("/api/projects/{id}/members", get(list_members))
        .route("/api/projects/{id}/members/{user_id}", put(change_role).delete(remove_member))
        .route("/api/invites/check", post(check_invite))
        .route("/api/invites/accept", post(accept_invite))
        .route("/api/invites/signup", post(signup_with_invite))
        .with_state(state)
}

/// Whether the server and its database are up, and whether it needs its first admin.
async fn health(State(state): State<AppState>) -> Result<Json<HealthResponse>, AppError> {
    let has_users: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)")
        .fetch_one(&state.db)
        .await
        .map_err(|e| AppError::Unavailable(format!("health check: {e}")))?;
    Ok(Json(HealthResponse {
        status: "ok".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: API_VERSION,
        needs_setup: !has_users,
        can_email: state.mailer.is_some(),
    }))
}

/// Makes the first account, the admin, using the setup code from the server's log.
async fn setup(State(state): State<AppState>, Body(req): Body<SetupRequest>) -> Result<Json<SessionResponse>, AppError> {
    let username = normalize_username(&req.username)?;
    check_new_password(&req.password)?;
    {
        let code = state.setup_code.lock().unwrap();
        match code.as_deref() {
            None => return Err(AppError::Conflict("This server already has an admin. Sign in instead.".into())),
            Some(code) if !same_code(code, &req.setup_code) => {
                return Err(AppError::Forbidden("That setup code is wrong. It's in the server's log.".into()))
            }
            Some(_) => {}
        }
    }

    let password_hash = hash_password(req.password).await?;
    let mut tx = state.db.begin().await?;
    // Two setups at once must not make two admins: this lock makes the second wait,
    // and it then finds the first one's account.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('toolkit-server setup'))").execute(&mut *tx).await?;
    let has_users: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&mut *tx).await?;
    if has_users {
        return Err(AppError::Conflict("This server already has an admin. Sign in instead.".into()));
    }
    let user = create_user(&mut tx, &username, &password_hash, true).await?;
    let (token, expires_at) = create_session(&mut *tx, user.id, req.device_name).await?;
    tx.commit().await?;

    *state.setup_code.lock().unwrap() = None;
    tracing::info!("Made the admin account \"{username}\". The setup code no longer works.");
    Ok(Json(SessionResponse { token, expires_at, user }))
}

async fn login(State(state): State<AppState>, Body(req): Body<LoginRequest>) -> Result<Json<SessionResponse>, AppError> {
    let username = req.username.trim().to_lowercase();
    let limiter = &state.login_limiter;
    if limiter.is_blocked(&username) {
        return Err(AppError::TooManyRequests("Too many wrong passwords. Try again in 15 minutes.".into()));
    }

    let row: Option<(uuid::Uuid, String, bool)> =
        sqlx::query_as("SELECT id, password_hash, disabled_at IS NOT NULL FROM users WHERE username = $1")
            .bind(&username)
            .fetch_optional(&state.db)
            .await?;

    let stored_hash = row.as_ref().map(|(_, hash, _)| hash.clone());
    let password_ok = verify_password(req.password, stored_hash).await?;
    let Some((user_id, _, disabled)) = row.filter(|_| password_ok) else {
        limiter.record_failure(&username);
        tracing::info!("Wrong username or password for \"{username}\".");
        return Err(AppError::Unauthorized("Wrong username or password.".into()));
    };
    limiter.record_success(&username);
    if disabled {
        return Err(AppError::Forbidden("This account has been turned off by the server's admin.".into()));
    }

    let (token, expires_at) = create_session(&state.db, user_id, req.device_name).await?;
    let user = get_user(&state.db, user_id).await?;
    tracing::info!("\"{username}\" signed in.");
    Ok(Json(SessionResponse { token, expires_at, user }))
}

/// Ends the session the request was made with. Other devices stay signed in.
async fn logout(State(state): State<AppState>, auth: AuthUser) -> Result<StatusCode, AppError> {
    sqlx::query("DELETE FROM sessions WHERE id = $1").bind(auth.session_id).execute(&state.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn me(State(state): State<AppState>, auth: AuthUser) -> Result<Json<UserInfo>, AppError> {
    Ok(Json(get_user(&state.db, auth.user_id).await?))
}

/// How big a push can be. Vault notes can be up to 1 MB each; the app sends
/// at most a few MB at once (`PUSH_BYTES` in team_sync.rs).
const PUSH_LIMIT: usize = 16 * 1024 * 1024;

/// Sends changes to rows of a project. See `sync::push`.
async fn push(State(state): State<AppState>, auth: AuthUser, Body(req): Body<PushRequest>) -> Result<Json<PushResponse>, AppError> {
    let project_id = req.project_id.clone();
    let changed = !req.changes.is_empty();
    let answer = sync::push(&state.db, auth.user_id, req).await?;
    if changed {
        state.live.changed(&project_id, Some(auth.session_id));
    }
    Ok(Json(answer))
}

/// The WebSocket for live updates. See live.rs.
async fn live(State(state): State<AppState>, auth: AuthUser, upgrade: WebSocketUpgrade) -> Result<Response, AppError> {
    let username = get_user(&state.db, auth.user_id).await?.username;
    Ok(upgrade.on_upgrade(move |socket| async move {
        crate::live::serve(&state.live, state.db.clone(), auth.session_id, username, socket).await;
    }))
}

/// Fetches the rows of a project changed since the last pull. See `sync::pull`.
async fn pull(State(state): State<AppState>, auth: AuthUser, Query(query): Query<PullQuery>) -> Result<Json<PullResponse>, AppError> {
    Ok(Json(sync::pull(&state.db, auth.user_id, query).await?))
}

/// One row's changes, with what it looked like after each. See `sync::history`.
async fn history(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<HistoryResponse>, AppError> {
    Ok(Json(sync::history(&state.db, auth.user_id, query).await?))
}

// ---------- Shared projects, invites and members (see `sharing`) ----------

async fn list_projects(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Vec<ProjectInfo>>, AppError> {
    Ok(Json(sharing::list_projects(&state.db, auth.user_id).await?))
}

async fn create_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<CreateProjectRequest>,
) -> Result<Json<ProjectInfo>, AppError> {
    Ok(Json(sharing::create_project(&state.db, auth.user_id, req).await?))
}

/// How big an export file can be: rows are small, and this leaves room for many.
const IMPORT_LIMIT: usize = 64 * 1024 * 1024;

async fn export_project(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> Result<Json<ProjectExport>, AppError> {
    Ok(Json(sharing::export_project(&state.db, auth.user_id, &id).await?))
}

async fn import_project(State(state): State<AppState>, auth: AuthUser, Body(req): Body<ProjectExport>) -> Result<Json<ProjectInfo>, AppError> {
    Ok(Json(sharing::import_project(&state.db, auth.user_id, req).await?))
}

async fn delete_project(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> Result<StatusCode, AppError> {
    sharing::delete_project(&state.db, auth.user_id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_invites(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> Result<Json<Vec<InviteInfo>>, AppError> {
    Ok(Json(sharing::list_invites(&state.db, auth.user_id, &id).await?))
}

async fn create_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Body(req): Body<CreateInviteRequest>,
) -> Result<Json<InviteCreated>, AppError> {
    match req.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        Some(email) => Ok(Json(mail::invite_by_email(&state, auth.user_id, &id, req.role, email, req.server_url.as_deref()).await?)),
        None => Ok(Json(sharing::create_invite(&state.db, auth.user_id, &id, req.role).await?)),
    }
}

/// Emails an invite again, with a new code.
async fn resend_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, invite_id)): Path<(String, uuid::Uuid)>,
    Body(req): Body<ResendInviteRequest>,
) -> Result<Json<InviteCreated>, AppError> {
    Ok(Json(mail::resend_invite(&state, auth.user_id, &id, invite_id, req.server_url.as_deref()).await?))
}

/// The admin checking the server's mail settings.
async fn test_email(State(state): State<AppState>, auth: AuthUser, Body(req): Body<TestEmailRequest>) -> Result<StatusCode, AppError> {
    mail::test_email(&state, auth.user_id, &req.to, req.server_url.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn cancel_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, invite_id)): Path<(String, uuid::Uuid)>,
) -> Result<StatusCode, AppError> {
    sharing::cancel_invite(&state.db, auth.user_id, &id, invite_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_members(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> Result<Json<Vec<MemberInfo>>, AppError> {
    Ok(Json(sharing::list_members(&state.db, auth.user_id, &id).await?))
}

async fn change_role(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user_id)): Path<(String, uuid::Uuid)>,
    Body(req): Body<ChangeRoleRequest>,
) -> Result<StatusCode, AppError> {
    sharing::change_role(&state.db, auth.user_id, &id, user_id, req.role).await?;
    // Their app hears sooner that it's a viewer now, or no longer one.
    state.live.changed(&id, None);
    Ok(StatusCode::NO_CONTENT)
}

/// An owner removing someone, or a member leaving (their own user ID).
async fn remove_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user_id)): Path<(String, uuid::Uuid)>,
) -> Result<StatusCode, AppError> {
    sharing::remove_member(&state.db, auth.user_id, &id, user_id).await?;
    state.live.changed(&id, None);
    Ok(StatusCode::NO_CONTENT)
}

/// What an invite code is for. Doesn't need signing in.
async fn check_invite(State(state): State<AppState>, Body(req): Body<InviteCodeRequest>) -> Result<Json<InvitePreview>, AppError> {
    Ok(Json(sharing::check_invite(&state.db, &req.code).await?))
}

async fn accept_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<InviteCodeRequest>,
) -> Result<Json<ProjectInfo>, AppError> {
    Ok(Json(sharing::accept_invite(&state.db, auth.user_id, &req.code).await?))
}

/// Makes an account with an invite code, for someone new to this server.
async fn signup_with_invite(
    State(state): State<AppState>,
    Body(req): Body<InviteSignupRequest>,
) -> Result<Json<InviteSignupResponse>, AppError> {
    let username = normalize_username(&req.username)?;
    check_new_password(&req.password)?;
    // A wrong code answers before the slow password hash runs.
    sharing::check_invite(&state.db, &req.code).await?;
    let password_hash = hash_password(req.password).await?;
    Ok(Json(sharing::signup_with_invite(&state.db, &req.code, &username, &password_hash, req.device_name).await?))
}
