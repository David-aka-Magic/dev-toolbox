//! A row's history: what it looked like after each change the server logged.
//!
//! The server's `changes` table keeps only what each change sent, not the whole
//! row, so the row as it was after each change is worked out by replaying them
//! in order. A field that lost a conflict (an `Overruled` on the incoming side)
//! didn't go in, so it's skipped; everything else the change sent did.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::change::Fields;
use crate::merge::{Overruled, Side};

/// One change as the server logged it, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Logged {
    pub seq: i64,
    /// The row's version after it. For a change that lost every conflict it
    /// was in, the version it left the row at.
    pub version: i64,
    /// What the change sent: the fields that changed, or none for a deletion.
    /// An imported row is logged as one change with every field, deleted or not.
    pub fields: Fields,
    pub deleted: bool,
    /// False when it lost every conflict it was in and changed nothing.
    pub applied: bool,
    pub overruled: Vec<Overruled>,
    pub made_by: Option<String>,
    pub made_at: DateTime<Utc>,
}

/// One step of a row's history, as `GET /api/sync/history` sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub seq: i64,
    pub version: i64,
    /// The username of whoever made it, if the server still knows them.
    pub made_by: Option<String>,
    pub made_at: DateTime<Utc>,
    /// What the change sent.
    pub sent: Fields,
    /// The change was a deletion.
    pub deleted: bool,
    /// False when it lost every conflict and changed nothing.
    pub applied: bool,
    /// What lost a conflict in it: its own values, or ones it replaced.
    pub overruled: Vec<Overruled>,
    /// The row's fields after this change, deleted or not. A deleted row keeps
    /// its fields, so putting back a version from before a deletion brings it back.
    pub fields: Fields,
    /// Whether the row was deleted after this change.
    pub row_deleted: bool,
}

/// Replays a row's changes, oldest first, into what it was after each of them.
pub fn replay(changes: &[Logged]) -> Vec<HistoryEntry> {
    let mut fields = Fields::new();
    let mut deleted = false;
    let mut entries = Vec::with_capacity(changes.len());
    for change in changes {
        if change.applied {
            // A deletion that lost doesn't get here (not applied), and an edit
            // that beat a deletion, or was made after seeing it, brings the row back.
            let lost = |field: &str| {
                change.overruled.iter().any(|o| o.side == Side::Incoming && o.field.as_deref() == Some(field))
            };
            for (field, value) in &change.fields {
                if !lost(field) {
                    fields.insert(field.clone(), value.clone());
                }
            }
            deleted = change.deleted;
        }
        entries.push(HistoryEntry {
            seq: change.seq,
            version: change.version,
            made_by: change.made_by.clone(),
            made_at: change.made_at,
            sent: change.fields.clone(),
            deleted: change.deleted,
            applied: change.applied,
            overruled: change.overruled.clone(),
            fields: fields.clone(),
            row_deleted: deleted,
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::{json, Value};

    fn logged(seq: i64, version: i64, fields: Value, deleted: bool) -> Logged {
        Logged {
            seq,
            version,
            fields: fields.as_object().unwrap().clone(),
            deleted,
            applied: true,
            overruled: vec![],
            made_by: Some("sam".into()),
            made_at: Utc.with_ymd_and_hms(2026, 12, 16, 10, 0, 0).unwrap(),
        }
    }

    fn after(entry: &HistoryEntry) -> Value {
        Value::Object(entry.fields.clone())
    }

    #[test]
    fn each_step_is_the_whole_row_after_it() {
        let history = replay(&[
            logged(1, 1, json!({ "name": "Design", "end": "12-05" }), false),
            logged(4, 2, json!({ "end": "12-09" }), false),
            logged(9, 3, json!({ "name": "Design review" }), false),
        ]);
        assert_eq!(after(&history[0]), json!({ "name": "Design", "end": "12-05" }));
        assert_eq!(after(&history[1]), json!({ "name": "Design", "end": "12-09" }));
        assert_eq!(after(&history[2]), json!({ "name": "Design review", "end": "12-09" }));
        assert_eq!(history[2].sent, *json!({ "name": "Design review" }).as_object().unwrap());
    }

    #[test]
    fn a_field_that_lost_a_conflict_didnt_go_in() {
        let mut partly = logged(5, 3, json!({ "name": "Mine", "end": "12-20" }), false);
        partly.overruled = vec![Overruled { field: Some("name".into()), value: Some(json!("Mine")), side: Side::Incoming }];
        let mut lost = logged(6, 3, json!({ "end": "01-01" }), false);
        lost.applied = false;
        lost.overruled = vec![Overruled { field: Some("end".into()), value: Some(json!("01-01")), side: Side::Incoming }];

        let history = replay(&[logged(1, 1, json!({ "name": "Theirs", "end": "12-05" }), false), partly, lost]);
        assert_eq!(after(&history[1]), json!({ "name": "Theirs", "end": "12-20" }));
        // Changed nothing, but it's in the history with what lost.
        assert!(!history[2].applied);
        assert_eq!(after(&history[2]), after(&history[1]));
    }

    #[test]
    fn a_deleted_row_keeps_its_fields_and_can_come_back() {
        let history = replay(&[
            logged(1, 1, json!({ "name": "Design" }), false),
            logged(2, 2, json!({}), true),
            logged(3, 3, json!({ "end": "12-09" }), false),
        ]);
        assert!(history[1].row_deleted);
        assert_eq!(after(&history[1]), json!({ "name": "Design" }));
        assert!(!history[2].row_deleted);
        assert_eq!(after(&history[2]), json!({ "name": "Design", "end": "12-09" }));
    }

    #[test]
    fn an_imported_deleted_row_has_its_fields() {
        let history = replay(&[logged(1, 7, json!({ "name": "Old" }), true)]);
        assert!(history[0].row_deleted);
        assert_eq!(after(&history[0]), json!({ "name": "Old" }));
    }
}
