//! Shared projects: putting a project on the server, inviting people to it,
//! and who's in it with which role. Syncing a shared project's rows is the same
//! as syncing a personal space (`sync.rs`), which checks the role on every change.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{PgConnection, PgPool};
use toolkit_sync::api::{
    CreateProjectRequest, ExportedItem, ExportedMember, ExportedProject, InviteCreated, InviteInfo, InvitePreview,
    InviteSignupResponse, MemberInfo, ProjectExport, ProjectInfo, SessionResponse, EXPORT_FORMAT, EXPORT_VERSION,
    INVITE_DAYS, MAX_EXPORT_ITEMS, ONLINE_WITHIN_SECS,
};
use toolkit_sync::{Fields, Item, Role, Stamp};
use uuid::Uuid;

use crate::accounts::{create_user, PERSONAL_PREFIX};
use crate::auth::{create_session, hash_token, new_readable_code, normalize_code};
use crate::error::AppError;

const NOT_IN_PROJECT: &str = "You aren't in that project, or it doesn't exist.";
const NEEDS_AN_OWNER: &str = "A project needs at least one owner. Make someone else an owner first.";

// ---------- Who may do what ----------

/// The role `user` has in a project, and whether it's a personal space.
/// Not being in a project and the project not existing look the same, so
/// nobody can find out which projects exist.
async fn access(db: &mut PgConnection, project_id: &str, user: Uuid) -> Result<(Role, bool), AppError> {
    let row: Option<(String, bool)> = sqlx::query_as(
        "SELECT m.role, p.personal_of IS NOT NULL
           FROM members m JOIN projects p ON p.id = m.project_id
          WHERE m.project_id = $1 AND m.user_id = $2",
    )
    .bind(project_id)
    .bind(user)
    .fetch_optional(&mut *db)
    .await?;
    let (role, personal) = row.ok_or_else(|| AppError::Forbidden(NOT_IN_PROJECT.into()))?;
    let role = role.parse().map_err(|e| AppError::Internal(format!("members.role: {e}")))?;
    Ok((role, personal))
}

/// Checks that `user` owns a shared project. `doing` finishes "Only the
/// project's owners can …".
async fn owner_of(db: &mut PgConnection, project_id: &str, user: Uuid, doing: &str) -> Result<(), AppError> {
    let (role, personal) = access(db, project_id, user).await?;
    if personal {
        return Err(AppError::Forbidden("Your personal space is only yours: it can't be shared.".into()));
    }
    if !role.can_manage_members() {
        return Err(AppError::Forbidden(format!("Only the project's owners can {doing}.")));
    }
    Ok(())
}

/// Makes changes to one project's members take turns, so two owners can't
/// each take away the other's owner role at once and leave the project without one.
async fn lock_project(db: &mut PgConnection, project_id: &str) -> Result<(), AppError> {
    sqlx::query("SELECT 1 FROM projects WHERE id = $1 FOR UPDATE").bind(project_id).execute(&mut *db).await?;
    Ok(())
}

async fn owner_count(db: &mut PgConnection, project_id: &str) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar("SELECT count(*) FROM members WHERE project_id = $1 AND role = 'owner'")
        .bind(project_id)
        .fetch_one(&mut *db)
        .await?)
}

/// SQL for when a user's app last used the server: their latest session that hasn't ended.
fn last_seen_sql(user: &str) -> String {
    format!("(SELECT max(s.last_used_at) FROM sessions s WHERE s.user_id = {user} AND s.expires_at > now())")
}

/// SQL for the usernames of a project's other members who are online, by name.
fn online_sql(project: &str, me: &str) -> String {
    format!(
        "ARRAY(SELECT u.username FROM members o JOIN users u ON u.id = o.user_id
                WHERE o.project_id = {project} AND o.user_id <> {me}
                  AND {} > now() - make_interval(secs => {ONLINE_WITHIN_SECS})
                ORDER BY u.username)",
        last_seen_sql("o.user_id")
    )
}

type MemberRow = (Uuid, String, String, DateTime<Utc>, Option<DateTime<Utc>>, bool);

type ProjectRow = (String, String, String, i64, DateTime<Utc>, Vec<String>);

fn to_info((id, name, role, member_count, created_at, online): ProjectRow) -> Result<ProjectInfo, AppError> {
    let role = role.parse().map_err(|e| AppError::Internal(format!("members.role: {e}")))?;
    Ok(ProjectInfo { id, name, role, member_count, created_at, online })
}

async fn project_info(db: &mut PgConnection, project_id: &str, user: Uuid) -> Result<ProjectInfo, AppError> {
    let sql = format!(
        "SELECT p.id, p.name, m.role, (SELECT count(*) FROM members c WHERE c.project_id = p.id), p.created_at, {}
           FROM projects p JOIN members m ON m.project_id = p.id AND m.user_id = $2
          WHERE p.id = $1",
        online_sql("p.id", "$2")
    );
    let row: Option<ProjectRow> = sqlx::query_as(&sql).bind(project_id).bind(user).fetch_optional(&mut *db).await?;
    to_info(row.ok_or_else(|| AppError::Forbidden(NOT_IN_PROJECT.into()))?)
}

// ---------- Projects ----------

/// Puts a project on the server, with `user` as its owner. Sending the same
/// project again (say, after the answer got lost) gives back the one already made.
/// Checks a new shared project's ID and name, and gives back the name trimmed.
fn check_new_project<'a>(id: &str, name: &'a str) -> Result<&'a str, AppError> {
    if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Err(AppError::bad_request("A project's ID needs 1 to 200 characters."));
    }
    if id.starts_with(PERSONAL_PREFIX) {
        return Err(AppError::bad_request(format!("A shared project's ID can't start with \"{PERSONAL_PREFIX}\".")));
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::bad_request("A project's name needs 1 to 100 characters."));
    }
    Ok(name)
}

pub async fn create_project(db: &PgPool, user: Uuid, request: CreateProjectRequest) -> Result<ProjectInfo, AppError> {
    let id = request.id.as_str();
    let name = check_new_project(id, &request.name)?;

    let mut tx = db.begin().await?;
    let made = sqlx::query("INSERT INTO projects (id, name, created_by) VALUES ($1, $2, $3) ON CONFLICT (id) DO NOTHING")
        .bind(id)
        .bind(name)
        .bind(user)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 1;
    if made {
        sqlx::query("INSERT INTO members (project_id, user_id, role) VALUES ($1, $2, 'owner')")
            .bind(id)
            .bind(user)
            .execute(&mut *tx)
            .await?;
    } else if access(&mut tx, id, user).await.is_err() {
        return Err(AppError::Conflict("A project with that ID is already on this server.".into()));
    }
    let info = project_info(&mut tx, id, user).await?;
    tx.commit().await?;
    if made {
        tracing::info!("Project {id} is now shared.");
    }
    Ok(info)
}

/// The shared projects `user` is in, by name.
pub async fn list_projects(db: &PgPool, user: Uuid) -> Result<Vec<ProjectInfo>, AppError> {
    let sql = format!(
        "SELECT p.id, p.name, m.role, (SELECT count(*) FROM members c WHERE c.project_id = p.id), p.created_at, {}
           FROM projects p JOIN members m ON m.project_id = p.id AND m.user_id = $1
          WHERE p.personal_of IS NULL
          ORDER BY lower(p.name), p.id",
        online_sql("p.id", "$1")
    );
    let rows: Vec<ProjectRow> = sqlx::query_as(&sql).bind(user).fetch_all(db).await?;
    rows.into_iter().map(to_info).collect()
}

/// Deletes a shared project from the server, with its rows, history, members
/// and invites. Copies already on people's computers stay there.
pub async fn delete_project(db: &PgPool, user: Uuid, project_id: &str) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    owner_of(&mut tx, project_id, user, "delete it").await?;
    sqlx::query("DELETE FROM projects WHERE id = $1").bind(project_id).execute(&mut *tx).await?;
    tx.commit().await?;
    tracing::info!("Project {project_id} was deleted from the server.");
    Ok(())
}

// ---------- Moving a project to another server ----------

type ExportRow = (String, String, Json<Fields>, i64, Json<BTreeMap<String, Stamp>>, Option<Json<Stamp>>);

/// Everything in a shared project, for its owners, to import onto another server.
pub async fn export_project(db: &PgPool, user: Uuid, project_id: &str) -> Result<ProjectExport, AppError> {
    let mut tx = db.begin().await?;
    owner_of(&mut tx, project_id, user, "export it").await?;
    let (id, name, created_at): (String, String, DateTime<Utc>) =
        sqlx::query_as("SELECT id, name, created_at FROM projects WHERE id = $1").bind(project_id).fetch_one(&mut *tx).await?;
    let members: Vec<(String, String)> = sqlx::query_as(
        "SELECT u.username, m.role FROM members m JOIN users u ON u.id = m.user_id
          WHERE m.project_id = $1 ORDER BY u.username",
    )
    .bind(project_id)
    .fetch_all(&mut *tx)
    .await?;
    let rows: Vec<ExportRow> =
        sqlx::query_as("SELECT kind, id, fields, version, stamps, deleted_stamp FROM items WHERE project_id = $1 ORDER BY seq")
            .bind(project_id)
            .fetch_all(&mut *tx)
            .await?;
    tx.commit().await?;
    if rows.len() > MAX_EXPORT_ITEMS {
        return Err(AppError::Conflict(format!(
            "This project has more than {MAX_EXPORT_ITEMS} rows, too many to export in one file."
        )));
    }
    let members = members
        .into_iter()
        .map(|(username, role)| {
            let role = role.parse().map_err(|e| AppError::Internal(format!("members.role: {e}")))?;
            Ok(ExportedMember { username, role })
        })
        .collect::<Result<_, AppError>>()?;
    let items = rows
        .into_iter()
        .map(|(kind, id, fields, version, stamps, deleted)| ExportedItem {
            kind,
            id,
            item: Item { version, fields: fields.0, stamps: stamps.0, deleted: deleted.map(|d| d.0) },
        })
        .collect();
    tracing::info!("Project {project_id} was exported.");
    Ok(ProjectExport {
        format: EXPORT_FORMAT.into(),
        version: EXPORT_VERSION,
        exported_at: Utc::now(),
        project: ExportedProject { id, name, created_at },
        members,
        items,
    })
}

/// Puts an exported project on this server, with `user` as its owner. Its rows
/// keep their versions and stamps; each gets a place in this server's order of
/// changes, logged as made by the importer. A project with the same ID that's
/// already here is left alone.
pub async fn import_project(db: &PgPool, user: Uuid, export: ProjectExport) -> Result<ProjectInfo, AppError> {
    if export.format != EXPORT_FORMAT {
        return Err(AppError::bad_request("That isn't a Dev Toolkit project export."));
    }
    if export.version > EXPORT_VERSION {
        return Err(AppError::bad_request("That export was made by a newer server. Update this one first."));
    }
    let id = export.project.id.as_str();
    let name = check_new_project(id, &export.project.name)?;
    if export.items.len() > MAX_EXPORT_ITEMS {
        return Err(AppError::bad_request(format!("An export can hold at most {MAX_EXPORT_ITEMS} rows.")));
    }
    let mut seen = std::collections::HashSet::new();
    for row in &export.items {
        crate::sync::check_row(&row.kind, &row.id)?;
        if row.item.version < 1 {
            return Err(AppError::bad_request("Every row in an export has a version of 1 or more."));
        }
        if !seen.insert((row.kind.as_str(), row.id.as_str())) {
            return Err(AppError::bad_request(format!("The export has {} {} twice.", row.kind, row.id)));
        }
    }

    let mut tx = db.begin().await?;
    // It keeps the day it was first made, on the old server.
    let made = sqlx::query("INSERT INTO projects (id, name, created_by, created_at) VALUES ($1, $2, $3, $4) ON CONFLICT (id) DO NOTHING")
        .bind(id)
        .bind(name)
        .bind(user)
        .bind(export.project.created_at)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 1;
    if !made {
        return Err(AppError::Conflict(format!(
            "A project with that ID is already on this server, so \"{name}\" wasn't imported. Delete it here first to import it again."
        )));
    }
    sqlx::query("INSERT INTO members (project_id, user_id, role) VALUES ($1, $2, 'owner')")
        .bind(id)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    for row in &export.items {
        crate::sync::check_no_pictures(&row.kind, &row.item.fields)?;
        let seq: i64 = sqlx::query_scalar(
            "INSERT INTO changes (project_id, kind, item_id, fields, base_version, new_version, deleted, made_by, applied, overruled)
             VALUES ($1, $2, $3, $4, 0, $5, $6, $7, TRUE, '[]')
             RETURNING seq",
        )
        .bind(id)
        .bind(&row.kind)
        .bind(&row.id)
        .bind(Json(&row.item.fields))
        .bind(row.item.version)
        .bind(row.item.deleted.is_some())
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
        crate::sync::save(&mut tx, id, &row.kind, &row.id, &row.item, user, seq).await?;
    }
    let info = project_info(&mut tx, id, user).await?;
    tx.commit().await?;
    tracing::info!("Project {id} was imported with {} rows.", export.items.len());
    Ok(info)
}

// ---------- Invites ----------

/// A new invite code for a shared project. It works once, for [`INVITE_DAYS`]
/// days. Only its hash is kept, so this is the only time the code is seen.
pub async fn create_invite(db: &PgPool, user: Uuid, project_id: &str, role: Role) -> Result<InviteCreated, AppError> {
    let mut conn = db.acquire().await?;
    create_invite_in(&mut conn, user, project_id, role, None).await
}

/// [`create_invite`] in a transaction of the caller's, so that mail.rs can
/// take it back if the email doesn't go. `email` is kept with it.
pub async fn create_invite_in(
    db: &mut PgConnection,
    user: Uuid,
    project_id: &str,
    role: Role,
    email: Option<&str>,
) -> Result<InviteCreated, AppError> {
    if role == Role::Owner {
        return Err(AppError::bad_request(
            "An invite can make someone an editor or a viewer. To add an owner, invite them, then change their role.",
        ));
    }
    owner_of(db, project_id, user, "invite people").await?;

    let code = new_readable_code();
    type Made = (Uuid, DateTime<Utc>, DateTime<Utc>, Option<String>);
    let (id, created_at, expires_at, created_by): Made = sqlx::query_as(
        "INSERT INTO invites (id, project_id, code_hash, role, created_by, expires_at, email)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(days => $6), $7)
         RETURNING id, created_at, expires_at, (SELECT username FROM users WHERE id = $5)",
    )
    .bind(Uuid::new_v4())
    .bind(project_id)
    .bind(hash_token(&normalize_code(&code)))
    .bind(role.as_str())
    .bind(user)
    .bind(INVITE_DAYS as i32)
    .bind(email)
    .fetch_one(&mut *db)
    .await?;
    let invite = InviteInfo { id, role, created_by, created_at, expires_at, email: email.map(str::to_string), emailed_at: None };
    Ok(InviteCreated { code, invite })
}

/// Gives an invite that hasn't been used a new code, working for another
/// [`INVITE_DAYS`] days, for emailing it again. The old code stops working.
/// For owners, and only for an invite that was emailed.
pub async fn renew_invite(db: &mut PgConnection, user: Uuid, project_id: &str, invite_id: Uuid) -> Result<InviteCreated, AppError> {
    owner_of(db, project_id, user, "send invites again").await?;
    let code = new_readable_code();
    type Row = (String, Option<String>, DateTime<Utc>, DateTime<Utc>, Option<String>, Option<DateTime<Utc>>);
    let row: Option<Row> = sqlx::query_as(
        "UPDATE invites i SET code_hash = $1, expires_at = now() + make_interval(days => $2)
          WHERE i.id = $3 AND i.project_id = $4 AND i.used_at IS NULL AND i.email IS NOT NULL
          RETURNING i.role, (SELECT username FROM users WHERE id = i.created_by), i.created_at, i.expires_at, i.email, i.emailed_at",
    )
    .bind(hash_token(&normalize_code(&code)))
    .bind(INVITE_DAYS as i32)
    .bind(invite_id)
    .bind(project_id)
    .fetch_optional(&mut *db)
    .await?;
    let Some((role, created_by, created_at, expires_at, email, emailed_at)) = row else {
        return Err(AppError::NotFound("That invite isn't there any more, has been used, or wasn't sent by email.".into()));
    };
    let role = role.parse().map_err(|e| AppError::Internal(format!("invites.role: {e}")))?;
    Ok(InviteCreated { code, invite: InviteInfo { id: invite_id, role, created_by, created_at, expires_at, email, emailed_at } })
}

/// A project's invites that can still be used, newest first. For owners. An
/// emailed one that ran out in the last 30 days is listed too, so it can be sent again.
pub async fn list_invites(db: &PgPool, user: Uuid, project_id: &str) -> Result<Vec<InviteInfo>, AppError> {
    let mut conn = db.acquire().await?;
    owner_of(&mut conn, project_id, user, "see its invites").await?;
    type Row = (Uuid, String, Option<String>, DateTime<Utc>, DateTime<Utc>, Option<String>, Option<DateTime<Utc>>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT i.id, i.role, u.username, i.created_at, i.expires_at, i.email, i.emailed_at
           FROM invites i LEFT JOIN users u ON u.id = i.created_by
          WHERE i.project_id = $1 AND i.used_at IS NULL
            AND (i.expires_at > now() OR (i.email IS NOT NULL AND i.expires_at > now() - interval '30 days'))
          ORDER BY i.created_at DESC",
    )
    .bind(project_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|(id, role, created_by, created_at, expires_at, email, emailed_at)| {
            let role = role.parse().map_err(|e| AppError::Internal(format!("invites.role: {e}")))?;
            Ok(InviteInfo { id, role, created_by, created_at, expires_at, email, emailed_at })
        })
        .collect()
}

/// Stops an invite that hasn't been used from working. For owners.
pub async fn cancel_invite(db: &PgPool, user: Uuid, project_id: &str, invite_id: Uuid) -> Result<(), AppError> {
    let mut conn = db.acquire().await?;
    owner_of(&mut conn, project_id, user, "cancel invites").await?;
    let gone = sqlx::query("DELETE FROM invites WHERE id = $1 AND project_id = $2 AND used_at IS NULL")
        .bind(invite_id)
        .bind(project_id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(AppError::NotFound("That invite isn't there any more, or it has already been used.".into()));
    }
    Ok(())
}

struct FoundInvite {
    id: Uuid,
    project_id: String,
    project_name: String,
    role: Role,
    invited_by: Option<String>,
    expires_at: DateTime<Utc>,
}

/// The invite a code belongs to, if it can still be used. With `lock`, other
/// uses of it wait until this transaction ends, so a code can't be used twice.
async fn find_invite(db: &mut PgConnection, code: &str, lock: bool) -> Result<FoundInvite, AppError> {
    let sql = format!(
        "SELECT i.id, i.project_id, p.name, i.role, u.username, i.expires_at, i.used_at IS NOT NULL, i.expires_at <= now()
           FROM invites i
           JOIN projects p ON p.id = i.project_id
           LEFT JOIN users u ON u.id = i.created_by
          WHERE i.code_hash = $1 {}",
        if lock { "FOR UPDATE OF i" } else { "" }
    );
    type Row = (Uuid, String, String, String, Option<String>, DateTime<Utc>, bool, bool);
    let row: Option<Row> = sqlx::query_as(&sql).bind(hash_token(&normalize_code(code))).fetch_optional(&mut *db).await?;
    let Some((id, project_id, project_name, role, invited_by, expires_at, used, expired)) = row else {
        return Err(AppError::NotFound("That invite code isn't right. Check it with whoever sent it.".into()));
    };
    if used {
        return Err(AppError::Conflict("That invite code has already been used. Ask for a new one.".into()));
    }
    if expired {
        return Err(AppError::Conflict("That invite code has run out. Ask for a new one.".into()));
    }
    let role = role.parse().map_err(|e| AppError::Internal(format!("invites.role: {e}")))?;
    Ok(FoundInvite { id, project_id, project_name, role, invited_by, expires_at })
}

/// What a code invites to, without using it. Doesn't need signing in: only
/// someone who has the code learns the project's name.
pub async fn check_invite(db: &PgPool, code: &str) -> Result<InvitePreview, AppError> {
    let mut conn = db.acquire().await?;
    let invite = find_invite(&mut conn, code, false).await?;
    Ok(InvitePreview {
        project_id: invite.project_id,
        project_name: invite.project_name,
        role: invite.role,
        invited_by: invite.invited_by,
        expires_at: invite.expires_at,
    })
}

/// Uses an invite code: `user` joins its project with its role, and the code
/// stops working. Someone already in the project keeps their role, and the
/// code is left for someone else.
async fn use_invite(db: &mut PgConnection, code: &str, user: Uuid) -> Result<String, AppError> {
    let invite = find_invite(db, code, true).await?;
    let joined = sqlx::query("INSERT INTO members (project_id, user_id, role) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING")
        .bind(&invite.project_id)
        .bind(user)
        .bind(invite.role.as_str())
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 1;
    if !joined {
        return Err(AppError::Conflict(format!("You're already in {}.", invite.project_name)));
    }
    sqlx::query("UPDATE invites SET used_at = now(), used_by = $2 WHERE id = $1")
        .bind(invite.id)
        .bind(user)
        .execute(&mut *db)
        .await?;
    tracing::info!("Someone joined project {} with an invite.", invite.project_id);
    Ok(invite.project_id)
}

/// Joins a project with an invite code, for someone who's signed in.
pub async fn accept_invite(db: &PgPool, user: Uuid, code: &str) -> Result<ProjectInfo, AppError> {
    let mut tx = db.begin().await?;
    let project_id = use_invite(&mut tx, code, user).await?;
    let info = project_info(&mut tx, &project_id, user).await?;
    tx.commit().await?;
    Ok(info)
}

/// Makes an account with an invite code, joins its project and signs in, all
/// or nothing: if the username is taken, the code still works.
/// `username` and `password_hash` are already checked and hashed (`routes.rs`).
pub async fn signup_with_invite(
    db: &PgPool,
    code: &str,
    username: &str,
    password_hash: &str,
    device_name: Option<String>,
) -> Result<InviteSignupResponse, AppError> {
    let mut tx = db.begin().await?;
    // Checked first, so a wrong code says so rather than "username taken".
    find_invite(&mut tx, code, true).await?;
    let user = create_user(&mut tx, username, password_hash, false).await?;
    let project_id = use_invite(&mut tx, code, user.id).await?;
    let project = project_info(&mut tx, &project_id, user.id).await?;
    let (token, expires_at) = create_session(&mut *tx, user.id, device_name).await?;
    tx.commit().await?;
    tracing::info!("Made the account \"{username}\" with an invite.");
    Ok(InviteSignupResponse { session: SessionResponse { token, expires_at, user }, project })
}

// ---------- Members ----------

/// Who's in a project, owners first. Any member may look.
pub async fn list_members(db: &PgPool, user: Uuid, project_id: &str) -> Result<Vec<MemberInfo>, AppError> {
    let mut conn = db.acquire().await?;
    access(&mut conn, project_id, user).await?;
    let sql = format!(
        "SELECT u.id, u.username, m.role, m.joined_at, seen.at, COALESCE(seen.at > now() - make_interval(secs => {ONLINE_WITHIN_SECS}), FALSE)
           FROM members m JOIN users u ON u.id = m.user_id
           CROSS JOIN LATERAL (SELECT {} AS at) seen
          WHERE m.project_id = $1
          ORDER BY CASE m.role WHEN 'owner' THEN 0 WHEN 'editor' THEN 1 ELSE 2 END, u.username",
        last_seen_sql("u.id")
    );
    let rows: Vec<MemberRow> = sqlx::query_as(&sql).bind(project_id).fetch_all(&mut *conn).await?;
    rows.into_iter()
        .map(|(user_id, username, role, joined_at, last_seen, online)| {
            let role = role.parse().map_err(|e| AppError::Internal(format!("members.role: {e}")))?;
            Ok(MemberInfo { user_id, username, role, joined_at, last_seen, online })
        })
        .collect()
}

async fn role_of(db: &mut PgConnection, project_id: &str, member: Uuid) -> Result<Role, AppError> {
    let role: Option<String> = sqlx::query_scalar("SELECT role FROM members WHERE project_id = $1 AND user_id = $2")
        .bind(project_id)
        .bind(member)
        .fetch_optional(&mut *db)
        .await?;
    let role = role.ok_or_else(|| AppError::NotFound("They aren't in this project.".into()))?;
    role.parse().map_err(|e| AppError::Internal(format!("members.role: {e}")))
}

/// Gives a member another role. For owners, who may change their own as long
/// as another owner is left.
pub async fn change_role(db: &PgPool, user: Uuid, project_id: &str, member: Uuid, role: Role) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    lock_project(&mut tx, project_id).await?;
    owner_of(&mut tx, project_id, user, "change people's roles").await?;
    let current = role_of(&mut tx, project_id, member).await?;
    if current == Role::Owner && role != Role::Owner && owner_count(&mut tx, project_id).await? == 1 {
        return Err(AppError::Conflict(NEEDS_AN_OWNER.into()));
    }
    sqlx::query("UPDATE members SET role = $3 WHERE project_id = $1 AND user_id = $2")
        .bind(project_id)
        .bind(member)
        .bind(role.as_str())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Takes someone out of a project: an owner removing anyone, or a member
/// leaving. The last owner can't leave; they can delete the project instead.
pub async fn remove_member(db: &PgPool, user: Uuid, project_id: &str, member: Uuid) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    lock_project(&mut tx, project_id).await?;
    if member == user {
        let (_, personal) = access(&mut tx, project_id, user).await?;
        if personal {
            return Err(AppError::Forbidden("You can't leave your own personal space.".into()));
        }
    } else {
        owner_of(&mut tx, project_id, user, "remove people").await?;
    }
    let current = role_of(&mut tx, project_id, member).await?;
    if current == Role::Owner && owner_count(&mut tx, project_id).await? == 1 {
        let message = if member == user {
            "You're the only owner. Make someone else an owner first, or delete the project."
        } else {
            NEEDS_AN_OWNER
        };
        return Err(AppError::Conflict(message.into()));
    }
    sqlx::query("DELETE FROM members WHERE project_id = $1 AND user_id = $2")
        .bind(project_id)
        .bind(member)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// These need a Postgres to work in, like `sync.rs`'s: set TEST_DATABASE_URL,
/// or they're skipped.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::{pull, push};
    use crate::testing::{database, new_user};
    use serde_json::json;
    use toolkit_sync::api::{PullQuery, PushRequest, UserInfo};
    use toolkit_sync::{Change, Op};

    async fn shared(db: &PgPool, owner: &UserInfo) -> String {
        let id = format!("p-{}", Uuid::new_v4());
        create_project(db, owner.id, CreateProjectRequest { id: id.clone(), name: "Launch".into() }).await.unwrap();
        id
    }

    async fn invite(db: &PgPool, owner: &UserInfo, project: &str, role: Role) -> String {
        create_invite(db, owner.id, project, role).await.unwrap().code
    }

    fn change(id: &str, name: &str) -> Change {
        Change {
            kind: "gantt_tasks".into(),
            id: id.into(),
            base_version: 0,
            made_at: Utc::now(),
            op: Op::Upsert { fields: json!({ "name": name }).as_object().unwrap().clone() },
        }
    }

    #[tokio::test]
    async fn making_a_project_makes_you_its_owner() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let id = format!("p-{}", Uuid::new_v4());
        let made = create_project(&db, me.id, CreateProjectRequest { id: id.clone(), name: "  Launch ".into() }).await.unwrap();
        assert_eq!((made.name.as_str(), made.role, made.member_count), ("Launch", Role::Owner, 1));

        // Only shared projects are listed, not the personal space.
        assert_eq!(list_projects(&db, me.id).await.unwrap(), std::slice::from_ref(&made));
        // Sending it again gives back the same project; someone else can't take the ID.
        let again = create_project(&db, me.id, CreateProjectRequest { id: id.clone(), name: "Other".into() }).await.unwrap();
        assert_eq!(again, made);
        let stranger = new_user(&db).await;
        let taken = create_project(&db, stranger.id, CreateProjectRequest { id, name: "Mine".into() }).await;
        assert!(matches!(taken, Err(AppError::Conflict(_))));
    }

    #[tokio::test]
    async fn bad_projects_are_refused() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        for (id, name) in [("", "Launch"), ("p", "  "), ("personal-x", "Launch"), ("p\n", "Launch")] {
            let made = create_project(&db, me.id, CreateProjectRequest { id: id.into(), name: name.into() }).await;
            assert!(matches!(made, Err(AppError::BadRequest(_))), "{id:?} {name:?}");
        }
    }

    #[tokio::test]
    async fn an_invite_lets_a_friend_join_and_sync() {
        let Some(db) = database().await else { return };
        let (me, friend) = (new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        let code = invite(&db, &me, &project, Role::Editor).await;

        let preview = check_invite(&db, &code).await.unwrap();
        assert_eq!((preview.project_name.as_str(), preview.role), ("Launch", Role::Editor));
        assert_eq!(preview.invited_by.as_deref(), Some(me.username.as_str()));

        // Typed in lowercase without dashes, the way people do.
        let joined = accept_invite(&db, friend.id, &code.to_lowercase().replace('-', "")).await.unwrap();
        assert_eq!((joined.role, joined.member_count), (Role::Editor, 2));

        push(&db, friend.id, PushRequest { project_id: project.clone(), changes: vec![change("t1", "Design")] }).await.unwrap();
        let pulled = pull(&db, me.id, PullQuery { project_id: project.clone(), after: 0, limit: None }).await.unwrap();
        assert_eq!(pulled.items[0].fields["name"], "Design");

        let members = list_members(&db, friend.id, &project).await.unwrap();
        let roles: Vec<_> = members.iter().map(|m| (m.user_id, m.role)).collect();
        assert_eq!(roles, [(me.id, Role::Owner), (friend.id, Role::Editor)]);
    }

    #[tokio::test]
    async fn an_invite_works_once() {
        let Some(db) = database().await else { return };
        let (me, friend, other) = (new_user(&db).await, new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        let code = invite(&db, &me, &project, Role::Viewer).await;
        accept_invite(&db, friend.id, &code).await.unwrap();

        assert!(matches!(accept_invite(&db, other.id, &code).await, Err(AppError::Conflict(_))));
        assert!(matches!(check_invite(&db, &code).await, Err(AppError::Conflict(_))));
        assert!(list_invites(&db, me.id, &project).await.unwrap().is_empty());
        assert!(matches!(check_invite(&db, "AAAA-BBBB-CCCC").await, Err(AppError::NotFound(_))));
    }

    #[tokio::test]
    async fn a_viewer_from_an_invite_cant_change_anything() {
        let Some(db) = database().await else { return };
        let (me, friend) = (new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        accept_invite(&db, friend.id, &invite(&db, &me, &project, Role::Viewer).await).await.unwrap();
        let pushed = push(&db, friend.id, PushRequest { project_id: project, changes: vec![change("t1", "x")] }).await;
        assert!(matches!(pushed, Err(AppError::Forbidden(_))));
    }

    #[tokio::test]
    async fn someone_already_in_keeps_their_role_and_the_code_stays_open() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let project = shared(&db, &me).await;
        let code = invite(&db, &me, &project, Role::Viewer).await;
        assert!(matches!(accept_invite(&db, me.id, &code).await, Err(AppError::Conflict(_))));
        assert_eq!(list_members(&db, me.id, &project).await.unwrap()[0].role, Role::Owner);
        assert_eq!(list_invites(&db, me.id, &project).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn run_out_and_cancelled_invites_dont_work() {
        let Some(db) = database().await else { return };
        let (me, friend) = (new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;

        let old = invite(&db, &me, &project, Role::Editor).await;
        sqlx::query("UPDATE invites SET expires_at = now() - interval '1 minute' WHERE project_id = $1")
            .bind(&project)
            .execute(&db)
            .await
            .unwrap();
        assert!(matches!(accept_invite(&db, friend.id, &old).await, Err(AppError::Conflict(_))));

        let cancelled = create_invite(&db, me.id, &project, Role::Editor).await.unwrap();
        assert_eq!(list_invites(&db, me.id, &project).await.unwrap(), std::slice::from_ref(&cancelled.invite));
        cancel_invite(&db, me.id, &project, cancelled.invite.id).await.unwrap();
        assert!(matches!(accept_invite(&db, friend.id, &cancelled.code).await, Err(AppError::NotFound(_))));
        let twice = cancel_invite(&db, me.id, &project, cancelled.invite.id).await;
        assert!(matches!(twice, Err(AppError::NotFound(_))));
    }

    #[tokio::test]
    async fn signing_up_with_an_invite_makes_an_account_in_the_project() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let project = shared(&db, &me).await;
        let code = invite(&db, &me, &project, Role::Editor).await;
        let name = format!("t{}", &Uuid::new_v4().simple().to_string()[..16]);

        // A taken username leaves the code working.
        let taken = signup_with_invite(&db, &code, &me.username, "not a real hash", None).await;
        assert!(matches!(taken, Err(AppError::Conflict(_))));
        let made = signup_with_invite(&db, &code, &name, "not a real hash", Some("Laptop".into())).await.unwrap();
        assert_eq!(made.session.user.username, name);
        assert_eq!((made.project.id.as_str(), made.project.role), (project.as_str(), Role::Editor));
        assert!(!made.session.token.is_empty());

        let other = format!("t{}", &Uuid::new_v4().simple().to_string()[..16]);
        let reused = signup_with_invite(&db, &code, &other, "not a real hash", None).await;
        assert!(matches!(reused, Err(AppError::Conflict(_))));
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE username = $1)")
            .bind(&other)
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(!exists, "a used code mustn't leave an account behind");
    }

    #[tokio::test]
    async fn only_owners_manage_people() {
        let Some(db) = database().await else { return };
        let (me, editor, stranger) = (new_user(&db).await, new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        accept_invite(&db, editor.id, &invite(&db, &me, &project, Role::Editor).await).await.unwrap();

        let forbidden = |r: Result<_, AppError>| matches!(r, Err(AppError::Forbidden(_)));
        assert!(forbidden(create_invite(&db, editor.id, &project, Role::Viewer).await.map(|_| ())));
        assert!(forbidden(list_invites(&db, editor.id, &project).await.map(|_| ())));
        assert!(forbidden(change_role(&db, editor.id, &project, editor.id, Role::Owner).await));
        assert!(forbidden(remove_member(&db, editor.id, &project, me.id).await));
        assert!(forbidden(delete_project(&db, editor.id, &project).await));
        assert!(forbidden(list_members(&db, stranger.id, &project).await.map(|_| ())));
        assert!(forbidden(create_invite(&db, stranger.id, &project, Role::Viewer).await.map(|_| ())));
        let owner_invite = create_invite(&db, me.id, &project, Role::Owner).await;
        assert!(matches!(owner_invite, Err(AppError::BadRequest(_))));
    }

    #[tokio::test]
    async fn a_project_always_keeps_an_owner() {
        let Some(db) = database().await else { return };
        let (me, friend) = (new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        accept_invite(&db, friend.id, &invite(&db, &me, &project, Role::Editor).await).await.unwrap();

        let conflict = |r: Result<(), AppError>| matches!(r, Err(AppError::Conflict(_)));
        assert!(conflict(change_role(&db, me.id, &project, me.id, Role::Editor).await));
        assert!(conflict(remove_member(&db, me.id, &project, me.id).await));

        change_role(&db, me.id, &project, friend.id, Role::Owner).await.unwrap();
        change_role(&db, me.id, &project, me.id, Role::Viewer).await.unwrap();
        let roles: Vec<_> = list_members(&db, me.id, &project).await.unwrap().iter().map(|m| (m.user_id, m.role)).collect();
        assert_eq!(roles, [(friend.id, Role::Owner), (me.id, Role::Viewer)]);
    }

    #[tokio::test]
    async fn members_can_leave_and_owners_can_remove_them() {
        let Some(db) = database().await else { return };
        let (me, a, b) = (new_user(&db).await, new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        accept_invite(&db, a.id, &invite(&db, &me, &project, Role::Editor).await).await.unwrap();
        accept_invite(&db, b.id, &invite(&db, &me, &project, Role::Viewer).await).await.unwrap();

        remove_member(&db, a.id, &project, a.id).await.unwrap();
        remove_member(&db, me.id, &project, b.id).await.unwrap();
        assert_eq!(list_members(&db, me.id, &project).await.unwrap().len(), 1);
        assert!(list_projects(&db, a.id).await.unwrap().is_empty());
        let again = remove_member(&db, me.id, &project, b.id).await;
        assert!(matches!(again, Err(AppError::NotFound(_))));
    }

    #[tokio::test]
    async fn the_personal_space_cant_be_shared() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let mine = me.personal_project_id.as_str();
        assert!(matches!(create_invite(&db, me.id, mine, Role::Editor).await, Err(AppError::Forbidden(_))));
        assert!(matches!(delete_project(&db, me.id, mine).await, Err(AppError::Forbidden(_))));
        assert!(matches!(remove_member(&db, me.id, mine, me.id).await, Err(AppError::Forbidden(_))));
    }

    #[tokio::test]
    async fn renaming_the_project_row_renames_the_shared_project() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let project = shared(&db, &me).await;
        let mut rename = change(&project, "Launch v2");
        rename.kind = "projects".into();
        push(&db, me.id, PushRequest { project_id: project.clone(), changes: vec![rename] }).await.unwrap();
        assert_eq!(list_projects(&db, me.id).await.unwrap()[0].name, "Launch v2");
        // Another row's name doesn't.
        push(&db, me.id, PushRequest { project_id: project.clone(), changes: vec![change("t1", "Design")] }).await.unwrap();
        assert_eq!(list_projects(&db, me.id).await.unwrap()[0].name, "Launch v2");
    }

    /// A signed-in device for `user`, last used `minutes_ago`.
    async fn seen(db: &PgPool, user: Uuid, minutes_ago: i32) {
        sqlx::query(
            "INSERT INTO sessions (id, user_id, token_hash, last_used_at, expires_at)
             VALUES ($1, $2, $3, now() - make_interval(mins => $4), now() + interval '30 days')",
        )
        .bind(Uuid::new_v4())
        .bind(user)
        .bind(Uuid::new_v4().as_bytes().to_vec())
        .bind(minutes_ago)
        .execute(db)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn members_whose_app_used_the_server_lately_are_online() {
        let Some(db) = database().await else { return };
        let (me, friend, away) = (new_user(&db).await, new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        accept_invite(&db, friend.id, &invite(&db, &me, &project, Role::Editor).await).await.unwrap();
        accept_invite(&db, away.id, &invite(&db, &me, &project, Role::Viewer).await).await.unwrap();
        seen(&db, me.id, 0).await;
        seen(&db, friend.id, 0).await;
        // An old device and a newer one: the newer one counts.
        seen(&db, friend.id, 60).await;
        seen(&db, away.id, 10).await;

        // Everyone else who's online, not yourself.
        assert_eq!(list_projects(&db, me.id).await.unwrap()[0].online, std::slice::from_ref(&friend.username));
        assert_eq!(list_projects(&db, friend.id).await.unwrap()[0].online, std::slice::from_ref(&me.username));

        let members = list_members(&db, me.id, &project).await.unwrap();
        let online: Vec<(&str, bool, bool)> =
            members.iter().map(|m| (m.username.as_str(), m.online, m.last_seen.is_some())).collect();
        assert!(online.contains(&(me.username.as_str(), true, true)));
        assert!(online.contains(&(friend.username.as_str(), true, true)));
        assert!(online.contains(&(away.username.as_str(), false, true)));

        // Signed out everywhere: not online, and never seen as far as the server knows now.
        sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(friend.id).execute(&db).await.unwrap();
        assert!(list_projects(&db, me.id).await.unwrap()[0].online.is_empty());
        let friend_row = list_members(&db, me.id, &project).await.unwrap().into_iter().find(|m| m.user_id == friend.id).unwrap();
        assert_eq!((friend_row.online, friend_row.last_seen), (false, None));
    }

    #[tokio::test]
    async fn deleting_a_project_takes_everything_in_it() {
        let Some(db) = database().await else { return };
        let (me, friend) = (new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        accept_invite(&db, friend.id, &invite(&db, &me, &project, Role::Editor).await).await.unwrap();
        push(&db, me.id, PushRequest { project_id: project.clone(), changes: vec![change("t1", "Design")] }).await.unwrap();

        delete_project(&db, me.id, &project).await.unwrap();
        assert!(list_projects(&db, friend.id).await.unwrap().is_empty());
        let left: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM items WHERE project_id = $1) + (SELECT count(*) FROM changes WHERE project_id = $1)")
            .bind(&project)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(left, 0);
    }

    #[tokio::test]
    async fn an_exported_project_imports_with_its_rows_as_they_were() {
        let Some(db) = database().await else { return };
        let (me, friend) = (new_user(&db).await, new_user(&db).await);
        let project = shared(&db, &me).await;
        accept_invite(&db, friend.id, &invite(&db, &me, &project, Role::Viewer).await).await.unwrap();
        push(&db, me.id, PushRequest { project_id: project.clone(), changes: vec![change("t1", "Design"), change("t2", "Build")] })
            .await
            .unwrap();
        let mut renamed = change("t1", "Design it");
        renamed.base_version = 1;
        let gone = Change { kind: "gantt_tasks".into(), id: "t2".into(), base_version: 1, made_at: Utc::now(), op: Op::Delete };
        push(&db, me.id, PushRequest { project_id: project.clone(), changes: vec![renamed, gone] }).await.unwrap();

        // Only owners can take a copy.
        assert!(matches!(export_project(&db, friend.id, &project).await, Err(AppError::Forbidden(_))));
        let export = export_project(&db, me.id, &project).await.unwrap();
        assert_eq!((export.format.as_str(), export.project.name.as_str(), export.items.len()), (EXPORT_FORMAT, "Launch", 2));
        let people: Vec<_> = export.members.iter().map(|m| (m.username.as_str(), m.role)).collect();
        let mut want = vec![(me.username.as_str(), Role::Owner), (friend.username.as_str(), Role::Viewer)];
        want.sort_by_key(|w| w.0);
        assert_eq!(people, want);
        // It survives being written to a file and read back.
        let export: ProjectExport = serde_json::from_str(&serde_json::to_string(&export).unwrap()).unwrap();

        // The same database stands in for the new server: the old copy has to go first.
        let before = pull(&db, me.id, PullQuery { project_id: project.clone(), after: 0, limit: None }).await.unwrap();
        delete_project(&db, me.id, &project).await.unwrap();
        let newcomer = new_user(&db).await;
        let made = import_project(&db, newcomer.id, export.clone()).await.unwrap();
        assert_eq!((made.id.as_str(), made.name.as_str(), made.role, made.member_count), (project.as_str(), "Launch", Role::Owner, 1));
        assert_eq!(made.created_at, export.project.created_at);

        let after = pull(&db, newcomer.id, PullQuery { project_id: project.clone(), after: 0, limit: None }).await.unwrap();
        let rows = |items: &[toolkit_sync::api::SyncedItem]| {
            let mut rows: Vec<_> = items.iter().map(|i| (i.id.clone(), i.version, i.deleted, i.fields.clone())).collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            rows
        };
        assert_eq!(rows(&after.items), rows(&before.items));
        assert_eq!(export_project(&db, newcomer.id, &project).await.unwrap().items, export.items);

        // An app that had the rows from the old server carries on from the same versions.
        let mut next = change("t1", "Design it well");
        next.base_version = 2;
        let pushed = push(&db, newcomer.id, PushRequest { project_id: project.clone(), changes: vec![next] }).await.unwrap();
        let item = pushed.results[0].item.as_ref().unwrap();
        assert_eq!((item.version, item.fields["name"].as_str()), (3, Some("Design it well")));
        assert!(pushed.results[0].overruled.is_empty());

        // Importing again while it's here is refused, and changes nothing.
        assert!(matches!(import_project(&db, newcomer.id, export).await, Err(AppError::Conflict(_))));
    }

    #[tokio::test]
    async fn broken_exports_are_refused_whole() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let project = shared(&db, &me).await;
        push(&db, me.id, PushRequest { project_id: project.clone(), changes: vec![change("t1", "Design")] }).await.unwrap();
        let good = export_project(&db, me.id, &project).await.unwrap();
        delete_project(&db, me.id, &project).await.unwrap();

        let mut wrong_format = good.clone();
        wrong_format.format = "something-else".into();
        let mut newer = good.clone();
        newer.version = EXPORT_VERSION + 1;
        let mut personal = good.clone();
        personal.project.id = format!("{PERSONAL_PREFIX}x");
        let mut twice = good.clone();
        twice.items.push(twice.items[0].clone());
        let mut bad_kind = good.clone();
        bad_kind.items[0].kind = "Gantt Tasks".into();
        let mut no_version = good.clone();
        no_version.items[0].item.version = 0;
        for (what, export) in
            [("format", wrong_format), ("newer", newer), ("personal", personal), ("twice", twice), ("kind", bad_kind), ("version", no_version)]
        {
            assert!(matches!(import_project(&db, me.id, export).await, Err(AppError::BadRequest(_))), "{what}");
        }
        assert!(list_projects(&db, me.id).await.unwrap().is_empty());
        import_project(&db, me.id, good).await.unwrap();
    }
}
