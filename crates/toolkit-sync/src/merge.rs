//! The conflict rules: how the server applies a change to its copy of a row,
//! and how the app works out which fields to send.
//!
//! The rules, from docs/team-server-plan.md section 7:
//! - A change based on the current version always applies. Someone who saw
//!   your edit and then changed it again isn't a conflict.
//! - Changes to different fields of the same row both apply.
//! - Two changes to the same field, where the later one's author hadn't seen
//!   the earlier one, are a conflict. The higher role wins; between equal
//!   roles, the change made later wins.
//! - A deletion and an edit the deleter hadn't seen are a conflict too,
//!   settled the same way.
//! - Whatever loses is returned as [`Overruled`], so it can go into the row's
//!   history instead of being lost.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::change::{Change, Fields, Item, Op, Stamp};
use crate::Role;

/// Whose value lost a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// The change being applied.
    Incoming,
    /// What the server had.
    Existing,
}

/// Something that lost a conflict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overruled {
    /// The field that lost, or `None` when it was a deletion that lost, or
    /// the whole row that a deletion beat.
    pub field: Option<String>,
    /// The losing value. `None` when a deletion lost.
    pub value: Option<Value>,
    pub side: Side,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The row after the change. `None` only when a row the server never had
    /// was deleted, which needs nothing kept.
    pub item: Option<Item>,
    /// Whether the row changed. When it did, its version went up by one and
    /// other computers need to hear of it.
    pub changed: bool,
    pub overruled: Vec<Overruled>,
}

/// A change the author's role doesn't allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// Applies `change`, made by someone with `role`, to the server's copy of a
/// row (`None` when the server doesn't have it yet). `now` is the server's
/// time: a `made_at` later than it counts as `now`, so a computer whose clock
/// runs ahead can't win every conflict.
pub fn apply(current: Option<&Item>, change: &Change, role: Role, now: DateTime<Utc>) -> Result<Outcome, Refused> {
    if !role.can_edit() {
        return Err(Refused(format!("A {role} can only look at this project, not change it.")));
    }
    let made_at = change.made_at.min(now);

    let Some(current) = current else {
        return Ok(match &change.op {
            Op::Delete => Outcome { item: None, changed: false, overruled: vec![] },
            Op::Upsert { fields } => {
                let stamp = Stamp { version: 1, role, made_at };
                let item = Item {
                    version: 1,
                    fields: fields.clone(),
                    stamps: fields.keys().map(|k| (k.clone(), stamp)).collect(),
                    deleted: None,
                };
                Outcome { item: Some(item), changed: true, overruled: vec![] }
            }
        });
    };

    let incoming = Stamp { version: current.version + 1, role, made_at };
    // A change made after the version this change was based on: its author hadn't seen it.
    let unseen = |stamp: &Stamp| stamp.version > change.base_version;
    let unchanged = |overruled| Ok(Outcome { item: Some(current.clone()), changed: false, overruled });
    let mut item = current.clone();
    let mut overruled = Vec::new();

    match &change.op {
        Op::Delete => {
            if current.deleted.is_some() {
                return unchanged(vec![]);
            }
            // The deletion has to beat every edit its author hadn't seen.
            let strongest_unseen = current
                .stamps
                .values()
                .filter(|s| unseen(s))
                .fold(None::<&Stamp>, |best, s| match best {
                    Some(b) if !s.beats(b) => Some(b),
                    _ => Some(s),
                });
            if let Some(strongest) = strongest_unseen {
                if !incoming.beats(strongest) {
                    return unchanged(vec![Overruled { field: None, value: None, side: Side::Incoming }]);
                }
                for (field, stamp) in &current.stamps {
                    if unseen(stamp) {
                        let value = current.fields.get(field).cloned();
                        overruled.push(Overruled { field: Some(field.clone()), value, side: Side::Existing });
                    }
                }
            }
            item.version = incoming.version;
            item.deleted = Some(incoming);
            Ok(Outcome { item: Some(item), changed: true, overruled })
        }

        Op::Upsert { fields } => {
            if let Some(deleted) = current.deleted {
                if unseen(&deleted) {
                    // An edit by someone who didn't know the row had been deleted.
                    if !incoming.beats(&deleted) {
                        let lost = fields.iter().map(|(field, value)| Overruled {
                            field: Some(field.clone()),
                            value: Some(value.clone()),
                            side: Side::Incoming,
                        });
                        return unchanged(lost.collect());
                    }
                    overruled.push(Overruled { field: None, value: None, side: Side::Existing });
                }
                // The row comes back: the edit beat the deletion, or its author
                // saw the deletion and made the row again.
                item.deleted = None;
                for (field, value) in fields {
                    item.fields.insert(field.clone(), value.clone());
                    item.stamps.insert(field.clone(), incoming);
                }
                item.version = incoming.version;
                return Ok(Outcome { item: Some(item), changed: true, overruled });
            }

            let mut changed = false;
            for (field, value) in fields {
                let old = current.fields.get(field);
                if old == Some(value) {
                    continue;
                }
                if let Some(stamp) = current.stamps.get(field).filter(|s| unseen(s)) {
                    if !incoming.beats(stamp) {
                        overruled.push(Overruled { field: Some(field.clone()), value: Some(value.clone()), side: Side::Incoming });
                        continue;
                    }
                    overruled.push(Overruled { field: Some(field.clone()), value: old.cloned(), side: Side::Existing });
                }
                item.fields.insert(field.clone(), value.clone());
                item.stamps.insert(field.clone(), incoming);
                changed = true;
            }
            if changed {
                item.version = incoming.version;
            }
            Ok(Outcome { item: Some(item), changed, overruled })
        }
    }
}

/// The fields of `now` that differ from the copy the server last confirmed
/// (`None` for a row the server has never had, which sends every field).
/// A field that has gone since is sent as `null`.
pub fn changed_fields(last_synced: Option<&Fields>, now: &Fields) -> Fields {
    let mut changed = Fields::new();
    for (field, value) in now {
        if last_synced.and_then(|last| last.get(field)) != Some(value) {
            changed.insert(field.clone(), value.clone());
        }
    }
    if let Some(last) = last_synced {
        for (field, value) in last {
            if !now.contains_key(field) && !value.is_null() {
                changed.insert(field.clone(), Value::Null);
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    /// 10:00 on a December day, plus `minutes`.
    fn at(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 15, 10, 0, 0).unwrap() + chrono::Duration::minutes(minutes)
    }

    /// Well after every change in these tests.
    fn now() -> DateTime<Utc> {
        at(24 * 60)
    }

    fn fields(value: serde_json::Value) -> Fields {
        value.as_object().unwrap().clone()
    }

    fn upsert(base_version: i64, minute: i64, value: serde_json::Value) -> Change {
        Change {
            kind: "gantt_tasks".into(),
            id: "t1".into(),
            base_version,
            made_at: at(minute),
            op: Op::Upsert { fields: fields(value) },
        }
    }

    fn delete(base_version: i64, minute: i64) -> Change {
        Change { kind: "gantt_tasks".into(), id: "t1".into(), base_version, made_at: at(minute), op: Op::Delete }
    }

    /// Applies a change that must be allowed and returns what came of it.
    fn run(item: Option<&Item>, change: Change, role: Role) -> Outcome {
        apply(item, &change, role, now()).unwrap()
    }

    /// A task named "Design" from 1 to 5 December, made by an editor at version 1.
    fn task() -> Item {
        run(None, upsert(0, 0, json!({ "name": "Design", "start": "12-01", "end": "12-05" })), Role::Editor)
            .item
            .unwrap()
    }

    fn lost(field: &str, value: serde_json::Value, side: Side) -> Overruled {
        Overruled { field: Some(field.into()), value: Some(value), side }
    }

    #[test]
    fn a_new_row_is_made_at_version_1() {
        let item = task();
        assert_eq!(item.version, 1);
        assert_eq!(item.fields["name"], "Design");
        assert!(item.stamps.values().all(|s| s.version == 1 && s.role == Role::Editor));
        assert!(item.deleted.is_none());
    }

    #[test]
    fn a_change_based_on_the_current_version_always_applies() {
        let v1 = task();
        let v2 = run(Some(&v1), upsert(1, 5, json!({ "name": "Design v2" })), Role::Owner).item.unwrap();
        // An editor who saw the owner's change and changed it again wins, despite the lower
        // role and an earlier clock: they saw it, so it isn't a conflict.
        let v3 = run(Some(&v2), upsert(2, 1, json!({ "name": "Design v3" })), Role::Editor);
        assert!(v3.changed);
        assert!(v3.overruled.is_empty());
        let v3 = v3.item.unwrap();
        assert_eq!((v3.version, v3.fields["name"].clone()), (3, json!("Design v3")));
        assert_eq!(v3.stamps["name"].version, 3);
        assert_eq!(v3.stamps["start"].version, 1);
    }

    #[test]
    fn changes_to_different_fields_both_stick() {
        // Both start from version 1: one moves the dates, the other renames it.
        let v1 = task();
        let moved = run(Some(&v1), upsert(1, 10, json!({ "start": "12-02", "end": "12-06" })), Role::Editor);
        let v2 = moved.item.unwrap();
        let renamed = run(Some(&v2), upsert(1, 5, json!({ "name": "Design review" })), Role::Editor);
        assert!(renamed.changed);
        assert!(renamed.overruled.is_empty());
        let v3 = renamed.item.unwrap();
        assert_eq!(v3.fields, fields(json!({ "name": "Design review", "start": "12-02", "end": "12-06" })));
        assert_eq!(v3.version, 3);
    }

    #[test]
    fn the_same_field_between_equal_roles_goes_to_the_later_change() {
        let v1 = task();
        // Sam renames it at 10:30 and it reaches the server first.
        let v2 = run(Some(&v1), upsert(1, 30, json!({ "name": "Sam's name" })), Role::Editor).item.unwrap();

        // Alex renamed it at 10:20, offline, and it arrives later: Alex's is the earlier change, so it loses.
        let earlier = run(Some(&v2), upsert(1, 20, json!({ "name": "Alex's name" })), Role::Editor);
        assert!(!earlier.changed);
        assert_eq!(earlier.item.as_ref().unwrap().fields["name"], "Sam's name");
        assert_eq!(earlier.overruled, [lost("name", json!("Alex's name"), Side::Incoming)]);

        // Had Alex renamed it at 10:40, Alex's would win, and Sam's is kept as the loser.
        let later = run(Some(&v2), upsert(1, 40, json!({ "name": "Alex's name" })), Role::Editor);
        assert!(later.changed);
        assert_eq!(later.item.as_ref().unwrap().fields["name"], "Alex's name");
        assert_eq!(later.overruled, [lost("name", json!("Sam's name"), Side::Existing)]);
    }

    #[test]
    fn the_same_field_goes_to_the_higher_role_whatever_the_time() {
        let v1 = task();
        let by_owner = run(Some(&v1), upsert(1, 10, json!({ "end": "12-09" })), Role::Owner).item.unwrap();
        let by_editor = run(Some(&by_owner), upsert(1, 50, json!({ "end": "12-20" })), Role::Editor);
        assert!(!by_editor.changed);
        assert_eq!(by_editor.item.unwrap().fields["end"], "12-09");

        let by_editor_first = run(Some(&v1), upsert(1, 50, json!({ "end": "12-20" })), Role::Editor).item.unwrap();
        let by_owner_after = run(Some(&by_editor_first), upsert(1, 10, json!({ "end": "12-09" })), Role::Owner);
        assert!(by_owner_after.changed);
        assert_eq!(by_owner_after.item.unwrap().fields["end"], "12-09");
    }

    #[test]
    fn only_the_conflicting_field_of_a_change_loses() {
        let v1 = task();
        let v2 = run(Some(&v1), upsert(1, 30, json!({ "name": "Kept" })), Role::Editor).item.unwrap();
        let mixed = run(Some(&v2), upsert(1, 20, json!({ "name": "Loses", "end": "12-07" })), Role::Editor);
        assert!(mixed.changed);
        let item = mixed.item.unwrap();
        assert_eq!((item.fields["name"].clone(), item.fields["end"].clone()), (json!("Kept"), json!("12-07")));
        assert_eq!(mixed.overruled, [lost("name", json!("Loses"), Side::Incoming)]);
    }

    #[test]
    fn setting_the_value_already_there_changes_nothing() {
        let v1 = task();
        let same = run(Some(&v1), upsert(1, 5, json!({ "name": "Design" })), Role::Editor);
        assert!(!same.changed);
        assert_eq!(same.item.unwrap().version, 1);

        // Nor is it a conflict when two people make the same change.
        let v2 = run(Some(&v1), upsert(1, 5, json!({ "name": "Same" })), Role::Editor).item.unwrap();
        let again = run(Some(&v2), upsert(1, 1, json!({ "name": "Same" })), Role::Editor);
        assert!(!again.changed && again.overruled.is_empty());
    }

    #[test]
    fn a_clock_running_ahead_counts_as_the_servers_time() {
        let v1 = task();
        let ahead = Change { made_at: now() + chrono::Duration::days(365), ..upsert(1, 0, json!({ "name": "From the future" })) };
        let v2 = run(Some(&v1), ahead, Role::Editor).item.unwrap();
        assert_eq!(v2.stamps["name"].made_at, now());
    }

    #[test]
    fn viewers_cant_change_anything() {
        let refused = apply(None, &upsert(0, 0, json!({ "name": "x" })), Role::Viewer, now());
        assert!(refused.is_err());
        assert!(apply(Some(&task()), &delete(1, 0), Role::Viewer, now()).is_err());
    }

    #[test]
    fn deleting_what_you_saw_deletes_it() {
        let v1 = task();
        let gone = run(Some(&v1), delete(1, 5), Role::Editor);
        assert!(gone.changed);
        let v2 = gone.item.unwrap();
        assert_eq!(v2.version, 2);
        assert_eq!(v2.deleted.unwrap().version, 2);
        // Its fields are kept, so it can come back.
        assert_eq!(v2.fields["name"], "Design");

        let again = run(Some(&v2), delete(1, 6), Role::Editor);
        assert!(!again.changed);
    }

    #[test]
    fn deleting_a_row_the_server_never_had_needs_nothing() {
        let outcome = run(None, delete(0, 0), Role::Editor);
        assert_eq!(outcome, Outcome { item: None, changed: false, overruled: vec![] });
    }

    #[test]
    fn a_deletion_against_an_unseen_edit_goes_to_the_later_one() {
        let v1 = task();
        let v2 = run(Some(&v1), upsert(1, 30, json!({ "name": "Renamed" })), Role::Editor).item.unwrap();

        // Deleted at 10:20, before the rename it hadn't seen: the rename wins and the row stays.
        let earlier = run(Some(&v2), delete(1, 20), Role::Editor);
        assert!(!earlier.changed);
        assert!(earlier.item.as_ref().unwrap().deleted.is_none());
        assert_eq!(earlier.overruled, [Overruled { field: None, value: None, side: Side::Incoming }]);

        // Deleted at 10:40, after it: the deletion wins, and the rename is what lost.
        let later = run(Some(&v2), delete(1, 40), Role::Editor);
        assert!(later.changed);
        assert!(later.item.unwrap().deleted.is_some());
        assert_eq!(later.overruled, [lost("name", json!("Renamed"), Side::Existing)]);
    }

    #[test]
    fn an_edit_against_an_unseen_deletion_goes_to_the_later_one() {
        let v1 = task();
        let v2 = run(Some(&v1), delete(1, 30), Role::Editor).item.unwrap();

        let earlier = run(Some(&v2), upsert(1, 20, json!({ "name": "Renamed" })), Role::Editor);
        assert!(!earlier.changed);
        assert!(earlier.item.unwrap().deleted.is_some());
        assert_eq!(earlier.overruled, [lost("name", json!("Renamed"), Side::Incoming)]);

        // Edited after the deletion: the row comes back with the edit.
        let later = run(Some(&v2), upsert(1, 40, json!({ "name": "Renamed" })), Role::Editor);
        assert!(later.changed);
        let back = later.item.unwrap();
        assert!(back.deleted.is_none());
        assert_eq!((back.version, back.fields["name"].clone(), back.fields["start"].clone()), (3, json!("Renamed"), json!("12-01")));
        assert_eq!(later.overruled, [Overruled { field: None, value: None, side: Side::Existing }]);
    }

    #[test]
    fn a_row_made_again_after_its_deletion_was_seen_comes_back() {
        let v1 = task();
        let v2 = run(Some(&v1), delete(1, 30), Role::Owner).item.unwrap();
        // Based on version 2, so its author saw the deletion: no conflict, even against an owner.
        let again = run(Some(&v2), upsert(2, 10, json!({ "name": "Design", "start": "12-03", "end": "12-04" })), Role::Editor);
        assert!(again.changed && again.overruled.is_empty());
        assert!(again.item.unwrap().deleted.is_none());
    }

    #[test]
    fn changed_fields_sends_only_what_changed() {
        let last = fields(json!({ "name": "Design", "start": "12-01", "note": "x" }));
        let now = fields(json!({ "name": "Design", "start": "12-02", "done": true }));
        assert_eq!(
            changed_fields(Some(&last), &now),
            fields(json!({ "start": "12-02", "done": true, "note": null }))
        );
        assert_eq!(changed_fields(None, &now), now);
        assert!(changed_fields(Some(&now), &now).is_empty());
        // A field that was null and is now missing hasn't changed.
        let with_null = fields(json!({ "name": "Design", "gone": null }));
        assert!(changed_fields(Some(&with_null), &fields(json!({ "name": "Design" }))).is_empty());
    }
}
