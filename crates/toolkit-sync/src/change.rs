//! What a change looks like, and what the server keeps for each synced row.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::Role;

/// A row's values by column (or, for rows kept as JSON, by top-level key).
pub type Fields = serde_json::Map<String, serde_json::Value>;

/// One row's change, as the app sends it to the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// Which kind of row, such as `gantt_tasks` or `saved_commands`.
    pub kind: String,
    /// The row's ID, the same on every computer.
    pub id: String,
    /// The server's version of the row that the app last had. 0 when the app
    /// has never had it from the server, such as for a row it just made.
    pub base_version: i64,
    /// When the edit was made on the computer. Decides which of two changes
    /// is the later one, so an edit made offline on Monday and sent on
    /// Wednesday doesn't beat one made on Tuesday.
    pub made_at: DateTime<Utc>,
    #[serde(flatten)]
    pub op: Op,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Op {
    /// Makes the row, or changes it. Holds only the fields that changed since
    /// `base_version`, or every field for a new row.
    Upsert { fields: Fields },
    Delete,
}

/// Who changed something, and when. Compared to settle a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// The row's version that this change made.
    pub version: i64,
    /// The role of the person who made it, in the row's project.
    pub role: Role,
    pub made_at: DateTime<Utc>,
}

impl Stamp {
    /// Whether this change wins a conflict with `other`: the higher role wins,
    /// and between equal roles the later change. A tie keeps what's there,
    /// so every computer ends up the same.
    pub fn beats(&self, other: &Stamp) -> bool {
        match self.role.rank().cmp(&other.role.rank()) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => self.made_at > other.made_at,
        }
    }
}

/// The server's copy of a synced row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Goes up by one with every change the server accepts.
    pub version: i64,
    pub fields: Fields,
    /// When each field last changed. A field that changed after the version a
    /// change was based on is one its author hadn't seen, which is a conflict.
    pub stamps: BTreeMap<String, Stamp>,
    /// Set while the row is deleted. Its fields are kept, so it can come back.
    pub deleted: Option<Stamp>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_change_as_json() {
        let change: Change = serde_json::from_value(json!({
            "kind": "gantt_tasks",
            "id": "t1",
            "base_version": 3,
            "made_at": "2026-12-15T10:00:00Z",
            "op": "upsert",
            "fields": { "name": "Design", "start": "2026-12-16" }
        }))
        .unwrap();
        assert_eq!(change.base_version, 3);
        assert!(matches!(&change.op, Op::Upsert { fields } if fields["name"] == "Design"));

        let delete = json!({
            "kind": "gantt_tasks", "id": "t1", "base_version": 4,
            "made_at": "2026-12-15T10:00:00Z", "op": "delete"
        });
        let parsed: Change = serde_json::from_value(delete.clone()).unwrap();
        assert_eq!(parsed.op, Op::Delete);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), delete);
    }
}
