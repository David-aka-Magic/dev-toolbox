//! Sending changes to the server (push) and fetching the ones made elsewhere (pull).
//! The conflict rules themselves are `toolkit_sync::apply`.

use std::collections::BTreeMap;

use chrono::Utc;
use sqlx::types::Json;
use sqlx::{PgPool, Postgres, Transaction};
use toolkit_sync::api::{
    HistoryQuery, HistoryResponse, PullQuery, PullResponse, PushRequest, PushResponse, PushResult, SyncedItem, MAX_HISTORY, MAX_PUSH,
};
use toolkit_sync::{apply, replay, Change, Fields, Item, Logged, Op, Overruled, Role, Stamp};
use uuid::Uuid;

use crate::error::AppError;

const DEFAULT_PULL: u32 = 500;
const MAX_PULL: u32 = 1000;

/// The role `user` has in `project_id`, or an error when they aren't in it.
/// Not being in a project and the project not existing look the same, so
/// nobody can find out which projects exist.
pub async fn member_role(db: &PgPool, project_id: &str, user: Uuid) -> Result<Role, AppError> {
    let role: Option<String> = sqlx::query_scalar("SELECT role FROM members WHERE project_id = $1 AND user_id = $2")
        .bind(project_id)
        .bind(user)
        .fetch_optional(db)
        .await?;
    let role = role.ok_or_else(|| AppError::Forbidden("You aren't in that project, or it doesn't exist.".into()))?;
    role.parse().map_err(|e| AppError::Internal(format!("members.role: {e}")))
}

/// A row kind names a table or a list, such as `gantt_tasks`.
pub(crate) fn check_row(kind: &str, id: &str) -> Result<(), AppError> {
    let kind_ok = !kind.is_empty()
        && kind.len() <= 64
        && kind.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if !kind_ok {
        return Err(AppError::bad_request(format!(
            "\"{kind}\" isn't a row kind: use 1 to 64 lowercase letters, numbers, dashes and underscores."
        )));
    }
    if id.is_empty() || id.len() > 200 {
        return Err(AppError::bad_request("A row's ID needs 1 to 200 characters."));
    }
    Ok(())
}

/// The server holds no pictures, so whoever runs it never has to look after
/// any: a Vault note with one written into its text (`data:image/...`) is
/// refused. The app leaves such notes out before sending (vault_sync.rs), so
/// only an app changed to send them anyway meets this.
pub(crate) fn check_no_pictures(kind: &str, fields: &Fields) -> Result<(), AppError> {
    let has_picture = |v: &serde_json::Value| v.as_str().is_some_and(|t| t.to_ascii_lowercase().contains("data:image/"));
    if kind == "vault_notes" && fields.values().any(has_picture) {
        return Err(AppError::bad_request(
            "This server doesn't keep pictures, and a note had one written into its text. Link to the picture instead.",
        ));
    }
    Ok(())
}

fn check_change(change: &Change) -> Result<(), AppError> {
    check_row(&change.kind, &change.id)?;
    if let Op::Upsert { fields } = &change.op {
        check_no_pictures(&change.kind, fields)?;
    }
    if change.base_version < 0 {
        return Err(AppError::bad_request("A change can't be based on a version below 0."));
    }
    Ok(())
}

/// Applies a batch of changes, in order, in one transaction: all of them are
/// saved or none are.
pub async fn push(db: &PgPool, user: Uuid, request: PushRequest) -> Result<PushResponse, AppError> {
    if request.changes.len() > MAX_PUSH {
        return Err(AppError::bad_request(format!("Send at most {MAX_PUSH} changes at once.")));
    }
    for change in &request.changes {
        check_change(change)?;
    }
    let role = member_role(db, &request.project_id, user).await?;
    if !role.can_edit() {
        return Err(AppError::Forbidden(format!("A {role} can only look at this project, not change it.")));
    }

    let mut tx = db.begin().await?;
    // Pushes to one project take turns. Each change's seq comes from one
    // counter as it's saved; if two pushes overlapped, a pull could see seq
    // 105 saved while 104 was still being saved, move past 104 and never get it.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('toolkit sync ' || $1))")
        .bind(&request.project_id)
        .execute(&mut *tx)
        .await?;

    let now = Utc::now();
    let project = request.project_id.as_str();
    let me: Option<String> = sqlx::query_scalar("SELECT username FROM users WHERE id = $1").bind(user).fetch_optional(&mut *tx).await?;
    let mut results = Vec::with_capacity(request.changes.len());
    for change in &request.changes {
        let current = load(&mut tx, project, &change.kind, &change.id).await?;
        let outcome = apply(current.as_ref().map(|(item, _, _)| item), change, role, now)
            .map_err(|refused| AppError::Forbidden(refused.0))?;

        // Logged when something happened: the row changed, or the change lost a
        // conflict and its values belong in the history.
        let mut seq = current.as_ref().map_or(0, |(_, seq, _)| *seq);
        let mut changed_by = current.and_then(|(_, _, by)| by);
        if outcome.changed || !outcome.overruled.is_empty() {
            let (fields, deleted) = match &change.op {
                Op::Upsert { fields } => (fields.clone(), false),
                Op::Delete => (Fields::new(), true),
            };
            let logged: i64 = sqlx::query_scalar(
                "INSERT INTO changes (project_id, kind, item_id, fields, base_version, new_version, deleted,
                                      made_by, made_at, applied, overruled)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                 RETURNING seq",
            )
            .bind(project)
            .bind(&change.kind)
            .bind(&change.id)
            .bind(Json(&fields))
            .bind(change.base_version)
            .bind(outcome.item.as_ref().map_or(0, |i| i.version))
            .bind(deleted)
            .bind(user)
            .bind(change.made_at.min(now))
            .bind(outcome.changed)
            .bind(Json(&outcome.overruled))
            .fetch_one(&mut *tx)
            .await?;
            if outcome.changed {
                seq = logged;
            }
        }

        if let (true, Some(item)) = (outcome.changed, &outcome.item) {
            save(&mut tx, project, &change.kind, &change.id, item, user, seq).await?;
            changed_by = me.clone();
            // A shared project's own row, renamed: the name in lists and invites follows.
            if change.kind == "projects" && change.id == project && item.deleted.is_none() {
                if let Some(name) = item.fields.get("name").and_then(|n| n.as_str()).map(str::trim).filter(|n| !n.is_empty()) {
                    sqlx::query("UPDATE projects SET name = $2 WHERE id = $1 AND personal_of IS NULL AND name <> $2")
                        .bind(project)
                        .bind(name.chars().take(100).collect::<String>())
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }

        results.push(PushResult {
            kind: change.kind.clone(),
            id: change.id.clone(),
            item: outcome.item.map(|item| synced(&change.kind, &change.id, item, seq, changed_by)),
            overruled: outcome.overruled,
        });
    }
    tx.commit().await?;
    Ok(PushResponse { results })
}

/// The rows of a project changed after `query.after`, oldest change first.
pub async fn pull(db: &PgPool, user: Uuid, query: PullQuery) -> Result<PullResponse, AppError> {
    member_role(db, &query.project_id, user).await?;
    let limit = query.limit.unwrap_or(DEFAULT_PULL).clamp(1, MAX_PULL) as usize;

    let rows: Vec<PulledRow> = sqlx::query_as(
        "SELECT i.kind, i.id, i.fields, i.version, i.deleted, i.seq, u.username
           FROM items i LEFT JOIN users u ON u.id = i.updated_by
          WHERE i.project_id = $1 AND i.seq > $2
          ORDER BY i.seq
          LIMIT $3",
    )
    .bind(&query.project_id)
    .bind(query.after)
    // One more than asked for, to know whether there are more.
    .bind(limit as i64 + 1)
    .fetch_all(db)
    .await?;

    let more = rows.len() > limit;
    let items: Vec<SyncedItem> = rows
        .into_iter()
        .take(limit)
        .map(|(kind, id, fields, version, deleted, seq, changed_by)| SyncedItem {
            kind,
            id,
            version,
            fields: fields.0,
            deleted,
            seq,
            changed_by,
        })
        .collect();
    let next_after = items.last().map_or(query.after, |i| i.seq);
    Ok(PullResponse { items, next_after, more })
}

/// One row's history in a project, newest first. Any member can read it, as
/// they can read the row. See `toolkit_sync::history`.
pub async fn history(db: &PgPool, user: Uuid, query: HistoryQuery) -> Result<HistoryResponse, AppError> {
    check_row(&query.kind, &query.id)?;
    member_role(db, &query.project_id, user).await?;
    // Every change is needed to work out the row after each one, however many
    // are sent back; rows rarely have more than a few hundred.
    let rows: Vec<LoggedRow> = sqlx::query_as(
        "SELECT c.seq, c.new_version, c.fields, c.deleted, c.applied, c.overruled, u.username, c.made_at
           FROM changes c LEFT JOIN users u ON u.id = c.made_by
          WHERE c.project_id = $1 AND c.kind = $2 AND c.item_id = $3
          ORDER BY c.seq",
    )
    .bind(&query.project_id)
    .bind(&query.kind)
    .bind(&query.id)
    .fetch_all(db)
    .await?;
    let logged: Vec<Logged> = rows
        .into_iter()
        .map(|(seq, version, fields, deleted, applied, overruled, made_by, made_at)| Logged {
            seq,
            version,
            fields: fields.0,
            deleted,
            applied,
            overruled: overruled.0,
            made_by,
            made_at,
        })
        .collect();
    let mut entries = replay(&logged);
    let more = entries.len() > MAX_HISTORY;
    entries.reverse();
    entries.truncate(MAX_HISTORY);
    Ok(HistoryResponse { entries, more })
}

type LoggedRow = (i64, i64, Json<Fields>, bool, bool, Json<Vec<Overruled>>, Option<String>, chrono::DateTime<Utc>);

fn synced(kind: &str, id: &str, item: Item, seq: i64, changed_by: Option<String>) -> SyncedItem {
    SyncedItem {
        kind: kind.into(),
        id: id.into(),
        version: item.version,
        deleted: item.deleted.is_some(),
        fields: item.fields,
        seq,
        changed_by,
    }
}

type PulledRow = (String, String, Json<Fields>, i64, bool, i64, Option<String>);

type StoredRow = (Json<Fields>, i64, Json<BTreeMap<String, Stamp>>, Option<Json<Stamp>>, i64, Option<String>);

/// The server's copy of a row, its seq and who changed it last, if it has one.
async fn load(
    tx: &mut Transaction<'_, Postgres>,
    project: &str,
    kind: &str,
    id: &str,
) -> Result<Option<(Item, i64, Option<String>)>, AppError> {
    let row: Option<StoredRow> = sqlx::query_as(
        "SELECT i.fields, i.version, i.stamps, i.deleted_stamp, i.seq, u.username
           FROM items i LEFT JOIN users u ON u.id = i.updated_by
          WHERE i.project_id = $1 AND i.kind = $2 AND i.id = $3",
    )
    .bind(project)
    .bind(kind)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(fields, version, stamps, deleted, seq, by)| {
        (Item { version, fields: fields.0, stamps: stamps.0, deleted: deleted.map(|d| d.0) }, seq, by)
    }))
}

pub(crate) async fn save(
    tx: &mut Transaction<'_, Postgres>,
    project: &str,
    kind: &str,
    id: &str,
    item: &Item,
    user: Uuid,
    seq: i64,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO items (project_id, kind, id, fields, version, deleted, stamps, deleted_stamp, updated_at, updated_by, seq)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now(), $9, $10)
         ON CONFLICT (project_id, kind, id) DO UPDATE SET
             fields = EXCLUDED.fields, version = EXCLUDED.version, deleted = EXCLUDED.deleted,
             stamps = EXCLUDED.stamps, deleted_stamp = EXCLUDED.deleted_stamp,
             updated_at = EXCLUDED.updated_at, updated_by = EXCLUDED.updated_by, seq = EXCLUDED.seq",
    )
    .bind(project)
    .bind(kind)
    .bind(id)
    .bind(Json(&item.fields))
    .bind(item.version)
    .bind(item.deleted.is_some())
    .bind(Json(&item.stamps))
    .bind(item.deleted.as_ref().map(Json))
    .bind(user)
    .bind(seq)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// These need a Postgres to work in. Set TEST_DATABASE_URL to one that can be
/// written to (each test makes its own users, so they don't get in each other's
/// way), or they're skipped. See the README's "Team server" section.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{database, new_user};
    use chrono::{DateTime, TimeZone};
    use serde_json::json;
    use toolkit_sync::api::UserInfo;
    use toolkit_sync::{Overruled, Side};

    fn at(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 15, 10, 0, 0).unwrap() + chrono::Duration::minutes(minutes)
    }

    fn upsert(id: &str, base_version: i64, minute: i64, fields: serde_json::Value) -> Change {
        Change {
            kind: "gantt_tasks".into(),
            id: id.into(),
            base_version,
            made_at: at(minute),
            op: Op::Upsert { fields: fields.as_object().unwrap().clone() },
        }
    }

    async fn send(db: &PgPool, user: &UserInfo, changes: Vec<Change>) -> Result<PushResponse, AppError> {
        push(db, user.id, PushRequest { project_id: user.personal_project_id.clone(), changes }).await
    }

    async fn fetch(db: &PgPool, user: &UserInfo, after: i64, limit: Option<u32>) -> Result<PullResponse, AppError> {
        pull(db, user.id, PullQuery { project_id: user.personal_project_id.clone(), after, limit }).await
    }

    #[tokio::test]
    async fn pushed_rows_come_back_from_pull_once() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let pushed = send(&db, &me, vec![
            upsert("t1", 0, 0, json!({ "name": "Design" })),
            upsert("t2", 0, 0, json!({ "name": "Build" })),
        ])
        .await
        .unwrap();
        assert!(pushed.results.iter().all(|r| r.item.as_ref().unwrap().version == 1 && r.overruled.is_empty()));
        assert!(pushed.results.iter().all(|r| r.item.as_ref().unwrap().changed_by.as_ref() == Some(&me.username)));

        let first = fetch(&db, &me, 0, None).await.unwrap();
        let names: Vec<_> = first.items.iter().map(|i| i.fields["name"].clone()).collect();
        assert_eq!(names, [json!("Design"), json!("Build")]);
        // Who changed them comes along, for the app's check before running someone else's command.
        assert!(first.items.iter().all(|i| i.changed_by.as_ref() == Some(&me.username)));
        assert!(!first.more);
        assert_eq!(first.next_after, first.items[1].seq);

        let again = fetch(&db, &me, first.next_after, None).await.unwrap();
        assert!(again.items.is_empty());
        assert_eq!(again.next_after, first.next_after);
    }

    #[tokio::test]
    async fn two_computers_changing_different_fields_both_stick() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design", "end": "12-05" }))]).await.unwrap();

        // Both computers had version 1. The laptop moves the end date, the desktop renames it.
        send(&db, &me, vec![upsert("t1", 1, 10, json!({ "end": "12-09" }))]).await.unwrap();
        let renamed = send(&db, &me, vec![upsert("t1", 1, 5, json!({ "name": "Design review" }))]).await.unwrap();

        let item = renamed.results[0].item.clone().unwrap();
        assert_eq!(item.version, 3);
        assert_eq!(item.fields, *json!({ "name": "Design review", "end": "12-09" }).as_object().unwrap());
        assert_eq!(fetch(&db, &me, 0, None).await.unwrap().items, [item]);
    }

    #[tokio::test]
    async fn a_lost_conflict_is_answered_and_kept_in_the_history() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design" }))]).await.unwrap();
        send(&db, &me, vec![upsert("t1", 1, 30, json!({ "name": "Later" }))]).await.unwrap();
        let after_second = fetch(&db, &me, 0, None).await.unwrap().next_after;

        let lost = send(&db, &me, vec![upsert("t1", 1, 20, json!({ "name": "Earlier" }))]).await.unwrap();
        let result = &lost.results[0];
        assert_eq!(result.item.as_ref().unwrap().fields["name"], "Later");
        assert_eq!(result.overruled, [Overruled { field: Some("name".into()), value: Some(json!("Earlier")), side: Side::Incoming }]);

        // Nothing changed, so there's nothing new to pull...
        assert!(fetch(&db, &me, after_second, None).await.unwrap().items.is_empty());
        // ...but the losing change is in the history.
        let (applied, overruled): (bool, Json<serde_json::Value>) = sqlx::query_as(
            "SELECT applied, overruled FROM changes WHERE project_id = $1 ORDER BY seq DESC LIMIT 1",
        )
        .bind(&me.personal_project_id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(!applied);
        assert_eq!(overruled.0[0]["value"], "Earlier");
    }

    #[tokio::test]
    async fn the_same_value_again_isnt_a_new_change() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design" }))]).await.unwrap();
        let mark = fetch(&db, &me, 0, None).await.unwrap().next_after;
        let same = send(&db, &me, vec![upsert("t1", 1, 5, json!({ "name": "Design" }))]).await.unwrap();
        assert_eq!(same.results[0].item.as_ref().unwrap().seq, mark);
        assert!(fetch(&db, &me, mark, None).await.unwrap().items.is_empty());
    }

    #[tokio::test]
    async fn deletions_reach_other_computers() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design" }))]).await.unwrap();
        let mark = fetch(&db, &me, 0, None).await.unwrap().next_after;
        let delete = Change { kind: "gantt_tasks".into(), id: "t1".into(), base_version: 1, made_at: at(5), op: Op::Delete };
        send(&db, &me, vec![delete]).await.unwrap();

        let pulled = fetch(&db, &me, mark, None).await.unwrap();
        assert_eq!(pulled.items.len(), 1);
        assert!(pulled.items[0].deleted);
        assert_eq!(pulled.items[0].version, 2);
    }

    #[tokio::test]
    async fn pulls_come_a_page_at_a_time() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let changes = (0..5).map(|i| upsert(&format!("t{i}"), 0, 0, json!({ "n": i }))).collect();
        send(&db, &me, changes).await.unwrap();

        let mut after = 0;
        let mut pages = Vec::new();
        loop {
            let page = fetch(&db, &me, after, Some(2)).await.unwrap();
            pages.push(page.items.len());
            after = page.next_after;
            if !page.more {
                break;
            }
        }
        assert_eq!(pages, [2, 2, 1]);
    }

    async fn history_of(db: &PgPool, user: &UserInfo, id: &str) -> Result<HistoryResponse, AppError> {
        let query = HistoryQuery { project_id: user.personal_project_id.clone(), kind: "gantt_tasks".into(), id: id.into() };
        history(db, user.id, query).await
    }

    #[tokio::test]
    async fn history_shows_the_row_after_each_change_newest_first() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design", "end": "12-05" }))]).await.unwrap();
        send(&db, &me, vec![upsert("t1", 1, 10, json!({ "end": "12-09" }))]).await.unwrap();
        // Lost to the change above: in the history, but changed nothing.
        send(&db, &me, vec![upsert("t1", 1, 5, json!({ "end": "12-01" }))]).await.unwrap();
        let delete = Change { kind: "gantt_tasks".into(), id: "t1".into(), base_version: 2, made_at: at(20), op: Op::Delete };
        send(&db, &me, vec![delete, upsert("t2", 0, 0, json!({ "name": "Other" }))]).await.unwrap();

        let answer = history_of(&db, &me, "t1").await.unwrap();
        assert!(!answer.more);
        let steps: Vec<_> = answer.entries.iter().map(|e| (e.version, e.applied, e.row_deleted, e.fields["end"].clone())).collect();
        assert_eq!(steps, [
            (3, true, true, json!("12-09")),
            (2, false, false, json!("12-09")),
            (2, true, false, json!("12-09")),
            (1, true, false, json!("12-05")),
        ]);
        assert!(answer.entries.iter().all(|e| e.made_by.as_ref() == Some(&me.username)));
        assert!(history_of(&db, &me, "never").await.unwrap().entries.is_empty());
    }

    #[tokio::test]
    async fn only_members_see_history() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let stranger = new_user(&db).await;
        send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design" }))]).await.unwrap();
        let query = HistoryQuery { project_id: me.personal_project_id.clone(), kind: "gantt_tasks".into(), id: "t1".into() };
        assert!(matches!(history(&db, stranger.id, query).await, Err(AppError::Forbidden(_))));
    }

    #[tokio::test]
    async fn notes_with_pictures_in_their_text_are_refused() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let note = |text: &str| Change {
            kind: "vault_notes".into(),
            id: "n1".into(),
            base_version: 0,
            made_at: at(0),
            op: Op::Upsert { fields: json!({ "path": "a.md", "content": text }).as_object().unwrap().clone() },
        };
        let refused = send(&db, &me, vec![note("![](Data:Image/png;base64,AAAA)")]).await;
        assert!(matches!(refused, Err(AppError::BadRequest(_))));
        send(&db, &me, vec![note("![](https://example.com/a.png)")]).await.unwrap();
    }

    #[tokio::test]
    async fn only_members_can_push_or_pull() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let stranger = new_user(&db).await;
        let mine = me.personal_project_id.clone();

        let pushed = push(&db, stranger.id, PushRequest { project_id: mine.clone(), changes: vec![] }).await;
        assert!(matches!(pushed, Err(AppError::Forbidden(_))));
        let pulled = pull(&db, stranger.id, PullQuery { project_id: mine, after: 0, limit: None }).await;
        assert!(matches!(pulled, Err(AppError::Forbidden(_))));
    }

    #[tokio::test]
    async fn viewers_can_pull_but_not_push() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let viewer = new_user(&db).await;
        sqlx::query("INSERT INTO members (project_id, user_id, role) VALUES ($1, $2, 'viewer')")
            .bind(&me.personal_project_id)
            .bind(viewer.id)
            .execute(&db)
            .await
            .unwrap();
        send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design" }))]).await.unwrap();

        let request = PushRequest { project_id: me.personal_project_id.clone(), changes: vec![upsert("t1", 1, 5, json!({ "name": "x" }))] };
        assert!(matches!(push(&db, viewer.id, request).await, Err(AppError::Forbidden(_))));
        let query = PullQuery { project_id: me.personal_project_id.clone(), after: 0, limit: None };
        assert_eq!(pull(&db, viewer.id, query).await.unwrap().items[0].fields["name"], "Design");
    }

    #[tokio::test]
    async fn a_batch_with_a_bad_change_saves_nothing() {
        let Some(db) = database().await else { return };
        let me = new_user(&db).await;
        let mut bad = upsert("t2", 0, 0, json!({}));
        bad.kind = "Not A Kind!".into();
        let result = send(&db, &me, vec![upsert("t1", 0, 0, json!({ "name": "Design" })), bad]).await;
        assert!(matches!(result, Err(AppError::BadRequest(_))));
        assert!(fetch(&db, &me, 0, None).await.unwrap().items.is_empty());

        let too_many = (0..=MAX_PUSH).map(|i| upsert(&format!("t{i}"), 0, 0, json!({}))).collect();
        assert!(matches!(send(&db, &me, too_many).await, Err(AppError::BadRequest(_))));
    }
}
