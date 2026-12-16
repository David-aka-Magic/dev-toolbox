//! Making accounts and reading them back.

use toolkit_sync::api::UserInfo;
use toolkit_sync::Role;
use uuid::Uuid;

use crate::error::AppError;

/// How a personal space's ID starts. A shared project's can't.
pub const PERSONAL_PREFIX: &str = "personal-";

/// The ID of a user's hidden personal space.
pub fn personal_project_id(user_id: Uuid) -> String {
    format!("{PERSONAL_PREFIX}{user_id}")
}

/// Makes an account together with its personal space, which only it belongs to.
/// `username` must already be checked with `auth::normalize_username`.
pub async fn create_user(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    username: &str,
    password_hash: &str,
    is_admin: bool,
) -> Result<UserInfo, AppError> {
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO users (id, username, password_hash, is_admin) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(username)
        .bind(password_hash)
        .bind(is_admin)
        .execute(&mut **tx)
        .await;
    if let Err(sqlx::Error::Database(e)) = &inserted {
        if e.is_unique_violation() {
            return Err(AppError::Conflict("That username is taken.".into()));
        }
    }
    inserted?;

    let project_id = personal_project_id(id);
    sqlx::query("INSERT INTO projects (id, name, personal_of, created_by) VALUES ($1, 'Personal', $2, $2)")
        .bind(&project_id)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO members (project_id, user_id, role) VALUES ($1, $2, $3)")
        .bind(&project_id)
        .bind(id)
        .bind(Role::Owner.as_str())
        .execute(&mut **tx)
        .await?;

    Ok(UserInfo { id, username: username.to_string(), is_admin, personal_project_id: project_id })
}

pub async fn get_user(db: impl sqlx::PgExecutor<'_>, id: Uuid) -> Result<UserInfo, AppError> {
    let row: Option<(String, bool)> = sqlx::query_as("SELECT username, is_admin FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?;
    let (username, is_admin) = row.ok_or_else(|| AppError::Unauthorized("This account no longer exists.".into()))?;
    Ok(UserInfo { id, username, is_admin, personal_project_id: personal_project_id(id) })
}
