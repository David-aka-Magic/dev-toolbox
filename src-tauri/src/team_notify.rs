//! Notices for Gantt tasks that someone else assigned to you.
//!
//! Each pull, before its rows are written in (sync_store::absorb), the tasks it
//! brings are compared with the server's copy from the last pull, which
//! sync_shadow keeps. A task whose "Assigned to" now names the signed-in
//! account, and didn't before, is one to tell about, unless this account made
//! that change itself (on another computer, say). team_sync passes them to the
//! page, which shows a notice and a Windows notification.

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::Serialize;
use serde_json::Value;
use toolkit_sync::api::SyncedItem;

/// A task newly assigned to the signed-in account.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assigned {
    /// The shared project it came in, as sync_store names spaces.
    #[serde(skip)]
    pub space: String,
    /// The shared project's name, filled in by team_sync.
    pub project: String,
    pub chart_id: String,
    pub chart: String,
    pub task_id: String,
    pub title: String,
    /// Who assigned it.
    pub by: String,
}

/// Whether an "Assigned to" names `me`: the username, any case, with or
/// without an @ in front.
pub fn names(assigned_to: &str, me: &str) -> bool {
    let name = assigned_to.trim();
    let name = name.strip_prefix('@').unwrap_or(name);
    !me.is_empty() && name.eq_ignore_ascii_case(me)
}

fn text<'a>(fields: &'a serde_json::Map<String, Value>, field: &str) -> Option<&'a str> {
    fields.get(field).and_then(Value::as_str)
}

/// The tasks in `items`, pulled for `space` into gantt.db's `conn`, that someone
/// other than `me` assigned to `me`. Call it before the items are written in:
/// it compares them with what the last pull brought.
pub fn newly_assigned(conn: &Connection, space: &str, items: &[SyncedItem], me: &str) -> Result<Vec<Assigned>> {
    let mut found = Vec::new();
    for item in items.iter().filter(|i| i.kind == "gantt_tasks" && !i.deleted) {
        let Some(by) = item.changed_by.as_deref() else { continue };
        if by.eq_ignore_ascii_case(me) || !text(&item.fields, "assigned_to").is_some_and(|a| names(a, me)) {
            continue;
        }
        let before: Option<(String, bool)> = conn
            .query_row(
                "SELECT fields, deleted FROM sync_shadow WHERE space = ?1 AND tbl = 'gantt_tasks' AND row_key = ?2",
                params![space, item.id],
                |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
            )
            .optional()?;
        let had_it = before.is_some_and(|(fields, deleted)| {
            !deleted
                && serde_json::from_str::<serde_json::Map<String, Value>>(&fields)
                    .ok()
                    .and_then(|f| text(&f, "assigned_to").map(|a| names(a, me)))
                    .unwrap_or(false)
        });
        if had_it {
            continue;
        }
        let chart_id = text(&item.fields, "project_id").unwrap_or_default().to_string();
        // A chart shared just now comes in the same pull as its tasks.
        let chart = conn
            .query_row("SELECT name FROM gantt_projects WHERE id = ?1", [&chart_id], |r| r.get::<_, String>(0))
            .optional()?
            .or_else(|| {
                items
                    .iter()
                    .find(|i| i.kind == "gantt_projects" && i.id == chart_id)
                    .and_then(|i| text(&i.fields, "name").map(str::to_string))
            })
            .unwrap_or_default();
        found.push(Assigned {
            space: space.to_string(),
            project: String::new(),
            chart_id,
            chart,
            task_id: item.id.clone(),
            title: text(&item.fields, "title").unwrap_or_default().to_string(),
            by: by.to_string(),
        });
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync_store::{self, GANTT_TABLES};
    use serde_json::json;

    fn gantt() -> Connection {
        let conn = crate::gantt_db::initialize(std::path::Path::new(":memory:")).unwrap();
        sync_store::bind(&conn, GANTT_TABLES, "server me").unwrap();
        conn.execute("INSERT INTO gantt_projects (id, name, start_date) VALUES ('c1', 'Launch', '2026-12-01')", []).unwrap();
        conn
    }

    fn task(id: &str, assigned: Option<&str>, by: Option<&str>) -> SyncedItem {
        let fields = json!({ "id": id, "project_id": "c1", "title": "Write the docs", "assigned_to": assigned });
        SyncedItem {
            kind: "gantt_tasks".into(),
            id: id.into(),
            version: 2,
            fields: fields.as_object().unwrap().clone(),
            deleted: false,
            seq: 7,
            changed_by: by.map(str::to_string),
        }
    }

    /// What the last pull brought for `id`.
    fn had(conn: &Connection, id: &str, assigned: Option<&str>) {
        let fields = json!({ "id": id, "project_id": "c1", "title": "Write the docs", "assigned_to": assigned });
        conn.execute(
            "INSERT INTO sync_shadow (space, tbl, row_key, version, fields, deleted) VALUES ('p1', 'gantt_tasks', ?1, 1, ?2, 0)",
            params![id, fields.to_string()],
        )
        .unwrap();
    }

    #[test]
    fn names_the_username_in_any_case_with_or_without_an_at() {
        assert!(names("dana", "Dana"));
        assert!(names("  @DANA ", "dana"));
        assert!(!names("dana s", "dana"));
        assert!(!names("", ""));
    }

    #[test]
    fn a_task_someone_else_assigned_to_me_is_told() {
        let conn = gantt();
        had(&conn, "t1", Some("sam"));
        let found = newly_assigned(&conn, "p1", &[task("t1", Some("Me"), Some("sam"))], "me").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].chart.as_str(), found[0].title.as_str(), found[0].by.as_str()), ("Launch", "Write the docs", "sam"));
        assert_eq!(found[0].space, "p1");
    }

    #[test]
    fn a_new_task_assigned_to_me_is_told_with_its_new_chart() {
        let conn = gantt();
        let mut chart = task("c2", None, Some("sam"));
        chart.kind = "gantt_projects".into();
        chart.fields = json!({ "id": "c2", "name": "Website" }).as_object().unwrap().clone();
        let mut new = task("t9", Some("me"), Some("sam"));
        new.fields.insert("project_id".into(), json!("c2"));
        let found = newly_assigned(&conn, "p1", &[chart, new], "me").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].chart, "Website");
    }

    #[test]
    fn nothing_is_told_when_it_was_mine_already_i_did_it_or_it_is_someone_elses() {
        let conn = gantt();
        had(&conn, "t1", Some("me"));
        // Already mine; its dates changed.
        assert!(newly_assigned(&conn, "p1", &[task("t1", Some("me"), Some("sam"))], "me").unwrap().is_empty());
        // I assigned it to myself on another computer.
        assert!(newly_assigned(&conn, "p1", &[task("t2", Some("me"), Some("ME"))], "me").unwrap().is_empty());
        // Someone else's, or nobody knows who changed it.
        assert!(newly_assigned(&conn, "p1", &[task("t3", Some("sam"), Some("sam"))], "me").unwrap().is_empty());
        assert!(newly_assigned(&conn, "p1", &[task("t4", Some("me"), None)], "me").unwrap().is_empty());
        // Deleted.
        let mut gone = task("t5", Some("me"), Some("sam"));
        gone.deleted = true;
        assert!(newly_assigned(&conn, "p1", &[gone], "me").unwrap().is_empty());
    }
}
