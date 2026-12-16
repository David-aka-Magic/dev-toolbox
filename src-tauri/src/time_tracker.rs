//! The Time Tracker: a timer for what you're working on, with a list of what you've
//! timed. Entries are kept in `planner.db`, next to the Planner, so they're backed up
//! with it. At most one entry runs at a time: starting another stops it.
//!
//! Times are milliseconds since 1970, in UTC. The page groups them into days in the
//! computer's own time zone.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

use crate::planner_db::PlannerDb;

/// Every window reloads the entries when this fires.
const EVENT_CHANGED: &str = "time-entries-changed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeEntry {
    pub id: String,
    pub description: String,
    /// The Dev Toolkit project it's for, if any.
    pub project_id: Option<String>,
    /// Or a name typed in instead, for things that aren't a project, like "Cleaning".
    pub project_name: Option<String>,
    pub started_at: i64,
    /// None while it's running.
    pub ended_at: Option<i64>,
    /// How long you meant to focus for, to be told when it's up.
    pub focus_minutes: Option<i64>,
    /// Who timed it: their team server username, or None for an entry made here
    /// before signing in, which is this computer's own.
    #[serde(default)]
    pub by_user: Option<String>,
}

pub fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS time_entries (
            id            TEXT PRIMARY KEY,
            description   TEXT NOT NULL DEFAULT '',
            project_id    TEXT,
            project_name  TEXT,
            started_at    INTEGER NOT NULL,
            ended_at      INTEGER,
            focus_minutes INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_time_entries_started ON time_entries(started_at);
        ",
    )?;
    // Entries from before names could be typed in, and from before syncing.
    if conn.prepare("SELECT project_name FROM time_entries LIMIT 0").is_err() {
        conn.execute_batch("ALTER TABLE time_entries ADD COLUMN project_name TEXT;")?;
    }
    if conn.prepare("SELECT by_user FROM time_entries LIMIT 0").is_err() {
        conn.execute_batch("ALTER TABLE time_entries ADD COLUMN by_user TEXT;")?;
    }
    // Who "me" is here: the team server username this computer last synced as.
    conn.execute_batch("CREATE TABLE IF NOT EXISTS time_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
    // Tracked so it can sync one day; it doesn't yet.
    crate::sync_track::track(conn, "time_entries", &["id"])
}

const COLUMNS: &str = "id, description, project_id, project_name, started_at, ended_at, focus_minutes, by_user";

/// Entries timed on this computer's account: made here before signing in, or by the
/// username it syncs as. Teammates' entries for shared projects are the others.
const MINE: &str = "(by_user IS NULL OR by_user = (SELECT value FROM time_meta WHERE key = 'me'))";

/// Who this computer syncs as, as far as the Time Tracker knows.
const ME: &str = "(SELECT value FROM time_meta WHERE key = 'me')";

/// Makes entries made here before signing in `username`'s, and remembers it as who's
/// timing here. Run before each sync, so every entry that's sent says who made it.
pub fn claim_mine(conn: &Connection, username: &str) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO time_meta (key, value) VALUES ('me', ?1)", [username])?;
    conn.execute("UPDATE time_entries SET by_user = ?1 WHERE by_user IS NULL", [username])?;
    Ok(())
}

/// Whether an entry is one of this computer's account's own, which can be changed here.
pub fn is_mine(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn
        .query_row(&format!("SELECT {MINE} FROM time_entries WHERE id = ?1"), [id], |r| r.get::<_, bool>(0))
        .optional()?
        .unwrap_or(false))
}

fn time_table() -> &'static crate::sync_store::Table {
    crate::sync_store::table_of(crate::sync_store::PLANNER_TABLES, "time_entries").expect("time entries sync")
}

fn row_to_entry(row: &rusqlite::Row) -> Result<TimeEntry> {
    Ok(TimeEntry {
        id: row.get(0)?,
        description: row.get(1)?,
        project_id: row.get(2)?,
        project_name: row.get(3)?,
        started_at: row.get(4)?,
        ended_at: row.get(5)?,
        focus_minutes: row.get(6)?,
        by_user: row.get(7)?,
    })
}

/// What an entry is for: one of your projects, a name typed in, or neither.
#[derive(Debug, Clone, Copy, Default)]
pub struct For<'a> {
    pub project_id: Option<&'a str>,
    pub project_name: Option<&'a str>,
}

impl<'a> For<'a> {
    /// A project wins over a name; a blank name is no name.
    fn tidy(self) -> (Option<&'a str>, Option<&'a str>) {
        let id = self.project_id.filter(|id| !id.is_empty());
        let name = if id.is_some() { None } else { self.project_name.map(str::trim).filter(|n| !n.is_empty()) };
        (id, name)
    }
}

/// The names typed in before, most recently used first.
pub fn names(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT project_name FROM time_entries WHERE project_name IS NOT NULL
         GROUP BY project_name ORDER BY MAX(started_at) DESC LIMIT 50",
    )?;
    let names = stmt.query_map([], |r| r.get(0))?.collect();
    names
}

/// The entries that overlap `from`..`to`, newest first. A running entry overlaps
/// everything after it started. With `project`, everyone's for that project, as a
/// shared project's members' entries come here too; without, only your own.
pub fn list(conn: &Connection, from: i64, to: i64, project: Option<&str>) -> Result<Vec<TimeEntry>> {
    let whose = if project.is_some() { "project_id = ?3" } else { MINE };
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM time_entries
         WHERE started_at < ?2 AND (ended_at IS NULL OR ended_at > ?1) AND {whose}
         ORDER BY started_at DESC"
    ))?;
    let entries = match project {
        Some(project) => stmt.query_map(params![from, to, project], row_to_entry)?.collect(),
        None => stmt.query_map(params![from, to], row_to_entry)?.collect(),
    };
    entries
}

/// Your timer that's running, if any. Teammates' running timers aren't yours.
pub fn running(conn: &Connection) -> Result<Option<TimeEntry>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM time_entries WHERE ended_at IS NULL AND {MINE} ORDER BY started_at DESC LIMIT 1"),
        [],
        row_to_entry,
    )
    .optional()
}

/// Stops your timer at `at` (or when it started, if that's later).
pub fn stop(conn: &Connection, at: i64) -> Result<usize> {
    conn.execute(&format!("UPDATE time_entries SET ended_at = MAX(?1, started_at) WHERE ended_at IS NULL AND {MINE}"), [at])
}

/// Starts a new entry at `now`, stopping the one running.
pub fn start(
    conn: &Connection,
    id: &str,
    description: &str,
    what_for: For,
    focus_minutes: Option<i64>,
    now: i64,
) -> Result<()> {
    let (project_id, project_name) = what_for.tidy();
    let tx = conn.unchecked_transaction()?;
    stop(&tx, now)?;
    tx.execute(
        &format!(
            "INSERT INTO time_entries (id, description, project_id, project_name, started_at, focus_minutes, by_user)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, {ME})"
        ),
        params![id, description.trim(), project_id, project_name, now, focus_minutes.filter(|m| *m > 0)],
    )?;
    tx.commit()
}

/// Changes one of your entries. Moved to or from a shared project, it goes there and
/// is deleted from where it was.
pub fn update(conn: &Connection, id: &str, description: &str, what_for: For) -> Result<()> {
    let (project_id, project_name) = what_for.tidy();
    crate::sync_store::prepare(conn)?;
    let tx = conn.unchecked_transaction()?;
    let was_in = crate::sync_store::space_for(&tx, time_table(), id)?;
    tx.execute(
        &format!("UPDATE time_entries SET description = ?2, project_id = ?3, project_name = ?4 WHERE id = ?1 AND {MINE}"),
        params![id, description.trim(), project_id, project_name],
    )?;
    crate::sync_store::note_move(&tx, time_table(), id, &was_in)?;
    tx.commit()
}

/// Puts a deleted entry back as it was. A running one comes back stopped if another
/// has started since.
pub fn restore(conn: &Connection, entry: &TimeEntry) -> Result<()> {
    let ended_at = match entry.ended_at {
        None if running(conn)?.is_some() => Some(entry.started_at),
        ended_at => ended_at,
    };
    conn.execute(
        "INSERT OR REPLACE INTO time_entries (id, description, project_id, project_name, started_at, ended_at, focus_minutes, by_user)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            entry.id,
            entry.description,
            entry.project_id,
            entry.project_name,
            entry.started_at,
            ended_at,
            entry.focus_minutes,
            entry.by_user
        ],
    )?;
    Ok(())
}

/// Deletes one of your entries.
pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(&format!("DELETE FROM time_entries WHERE id = ?1 AND {MINE}"), [id])?;
    Ok(())
}

/// Leaves out the time the computer sat idle: the running entry ends when the idling
/// began. With `keep_going`, a new entry for the same thing starts at `now`.
pub fn drop_idle(conn: &Connection, new_id: &str, idle_since: i64, now: i64, keep_going: bool) -> Result<()> {
    let Some(entry) = running(conn)? else { return Ok(()) };
    let tx = conn.unchecked_transaction()?;
    stop(&tx, idle_since)?;
    if keep_going {
        tx.execute(
            "INSERT INTO time_entries (id, description, project_id, project_name, started_at, by_user) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![new_id, entry.description, entry.project_id, entry.project_name, now, entry.by_user],
        )?;
    }
    tx.commit()
}

// ─── Exporting ────────────────────────────────────────────────────────────────

/// What an entry was for, as words: its project's name, the name typed in, or neither.
fn for_words(entry: &TimeEntry, project_names: &HashMap<String, String>) -> String {
    match (&entry.project_id, &entry.project_name) {
        (Some(id), _) => project_names.get(id).cloned().unwrap_or_else(|| "Removed project".into()),
        (None, Some(name)) => name.clone(),
        (None, None) => String::new(),
    }
}

const NOTHING_IN_PARTICULAR: &str = "Nothing in particular";

fn local(ms: i64) -> NaiveDateTime {
    Local.timestamp_millis_opt(ms).single().map(|t| t.naive_local()).unwrap_or_default()
}

/// How long an entry ran, up to `now` if it's still running.
fn length(entry: &TimeEntry, now: i64) -> i64 {
    (entry.ended_at.unwrap_or(now) - entry.started_at).max(0)
}

/// Who timed an entry, as words: "You" for your own.
fn who_words(entry: &TimeEntry, me: Option<&str>) -> String {
    match entry.by_user.as_deref() {
        None => "You".into(),
        Some(who) if Some(who) == me => "You".into(),
        Some(who) => who.into(),
    }
}

/// Time per day and group, days in order and the most time first within a day. `group`
/// says what an entry counts towards, like what it was for. An entry counts on the day it
/// started. Groups that differ only in capitals count together, spelled as in the first
/// of `entries`.
pub fn by_day(entries: &[TimeEntry], group: impl Fn(&TimeEntry) -> String, now: i64) -> Vec<(NaiveDate, String, i64)> {
    let mut totals: BTreeMap<(NaiveDate, String), (String, i64)> = BTreeMap::new();
    for entry in entries {
        let words = group(entry);
        let slot = totals.entry((local(entry.started_at).date(), words.to_lowercase())).or_insert((words, 0));
        slot.1 += length(entry, now);
    }
    let mut rows: Vec<(NaiveDate, String, i64)> = totals.into_iter().map(|((day, _), (words, ms))| (day, words, ms)).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(b.2.cmp(&a.2)).then(a.1.cmp(&b.1)));
    rows
}

/// Excel keeps dates and times as days since the end of 1899.
fn excel_days(at: NaiveDateTime) -> f64 {
    let start = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap().and_hms_opt(0, 0, 0).unwrap();
    (at - start).num_milliseconds() as f64 / DAY_MS
}

const DAY_MS: f64 = 86_400_000.0;
const HOUR_MS: f64 = 3_600_000.0;

/// What an entry was for, as the export groups it: never blank.
fn for_group(entry: &TimeEntry, project_names: &HashMap<String, String>) -> String {
    let words = for_words(entry, project_names);
    if words.is_empty() {
        NOTHING_IN_PARTICULAR.to_string()
    } else {
        words
    }
}

/// Writes entries to an Excel workbook at `path`: the entries themselves, the time each
/// day went to each group, and the time each group got in all. Without `project`, your
/// own entries, grouped by what they were for; with one, everyone's for that project,
/// grouped by who timed them. Returns how many entries.
pub fn export_xlsx(
    conn: &Connection,
    path: &Path,
    project_names: &HashMap<String, String>,
    project: Option<&str>,
    now: i64,
) -> Result<usize, String> {
    use rust_xlsxwriter::{Format, FormatAlign, Workbook};
    let mut entries = list(conn, i64::MIN, i64::MAX, project).map_err(|e| e.to_string())?;
    entries.reverse();
    let me: Option<String> =
        conn.query_row(&format!("SELECT {ME}"), [], |r| r.get(0)).optional().map_err(|e| e.to_string())?.flatten();
    let group = |entry: &TimeEntry| match project {
        Some(_) => who_words(entry, me.as_deref()),
        None => for_group(entry, project_names),
    };
    let group_title = if project.is_some() { "Who" } else { "For" };

    let bold = Format::new().set_bold();
    let header = Format::new().set_bold().set_border_bottom(rust_xlsxwriter::FormatBorder::Thin);
    let date = Format::new().set_num_format("ddd, mmm d, yyyy").set_align(FormatAlign::Left);
    let date_bold = date.clone().set_bold();
    let time = Format::new().set_num_format("h:mm AM/PM");
    let hours = Format::new().set_num_format("0.00");
    let hours_bold = hours.clone().set_bold();
    let span = Format::new().set_num_format("[h]:mm");
    let span_bold = span.clone().set_bold();
    let err = |e: rust_xlsxwriter::XlsxError| e.to_string();

    let mut book = Workbook::new();

    // Every entry, oldest first.
    let sheet = book.add_worksheet().set_name("Entries").map_err(err)?;
    for (col, title) in ["Date", "Start", "End", "What", "For", "Who", "Hours", "Duration"].iter().enumerate() {
        sheet.write_with_format(0, col as u16, *title, &header).map_err(err)?;
    }
    for (i, entry) in entries.iter().enumerate() {
        let row = i as u32 + 1;
        let start = local(entry.started_at);
        let ms = length(entry, now) as f64;
        sheet.write_number_with_format(row, 0, excel_days(start.date().and_hms_opt(0, 0, 0).unwrap()), &date).map_err(err)?;
        sheet.write_number_with_format(row, 1, excel_days(start), &time).map_err(err)?;
        match entry.ended_at {
            Some(end) => sheet.write_number_with_format(row, 2, excel_days(local(end)), &time).map_err(err)?,
            None => sheet.write(row, 2, "Running").map_err(err)?,
        };
        sheet.write(row, 3, entry.description.as_str()).map_err(err)?;
        sheet.write(row, 4, for_words(entry, project_names)).map_err(err)?;
        sheet.write(row, 5, who_words(entry, me.as_deref())).map_err(err)?;
        sheet.write_number_with_format(row, 6, ms / HOUR_MS, &hours).map_err(err)?;
        sheet.write_number_with_format(row, 7, ms / DAY_MS, &span).map_err(err)?;
    }
    sheet.set_column_width(0, 18).map_err(err)?;
    sheet.set_column_width(1, 10).map_err(err)?;
    sheet.set_column_width(2, 10).map_err(err)?;
    sheet.set_column_width(3, 40).map_err(err)?;
    sheet.set_column_width(4, 24).map_err(err)?;
    sheet.set_column_width(5, 16).map_err(err)?;
    sheet.set_freeze_panes(1, 0).map_err(err)?;
    if !entries.is_empty() {
        sheet.autofilter(0, 0, entries.len() as u32, 7).map_err(err)?;
    }

    // Each day's time by what it was for, with the day's total under it.
    let rows = by_day(&entries, group, now);
    let sheet = book.add_worksheet().set_name("By day").map_err(err)?;
    for (col, title) in ["Date", group_title, "Hours", "Duration"].iter().enumerate() {
        sheet.write_with_format(0, col as u16, *title, &header).map_err(err)?;
    }
    let mut row = 1u32;
    let mut i = 0;
    while i < rows.len() {
        let day = rows[i].0;
        let day_cell = excel_days(day.and_hms_opt(0, 0, 0).unwrap());
        let mut total = 0;
        while i < rows.len() && rows[i].0 == day {
            let (_, words, ms) = &rows[i];
            sheet.write_number_with_format(row, 0, day_cell, &date).map_err(err)?;
            sheet.write(row, 1, words.as_str()).map_err(err)?;
            sheet.write_number_with_format(row, 2, *ms as f64 / HOUR_MS, &hours).map_err(err)?;
            sheet.write_number_with_format(row, 3, *ms as f64 / DAY_MS, &span).map_err(err)?;
            total += ms;
            row += 1;
            i += 1;
        }
        sheet.write_number_with_format(row, 0, day_cell, &date_bold).map_err(err)?;
        sheet.write_with_format(row, 1, "Day total", &bold).map_err(err)?;
        sheet.write_number_with_format(row, 2, total as f64 / HOUR_MS, &hours_bold).map_err(err)?;
        sheet.write_number_with_format(row, 3, total as f64 / DAY_MS, &span_bold).map_err(err)?;
        row += 2;
    }
    sheet.set_column_width(0, 18).map_err(err)?;
    sheet.set_column_width(1, 28).map_err(err)?;
    sheet.set_freeze_panes(1, 0).map_err(err)?;

    // All the time each project, or name typed in, got.
    let mut overall: BTreeMap<String, (String, i64)> = BTreeMap::new();
    for (_, words, ms) in &rows {
        overall.entry(words.to_lowercase()).or_insert((words.clone(), 0)).1 += ms;
    }
    let mut overall: Vec<(String, i64)> = overall.into_values().collect();
    overall.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let sheet = book.add_worksheet().set_name(if project.is_some() { "By person" } else { "By project" }).map_err(err)?;
    for (col, title) in [group_title, "Hours", "Duration"].iter().enumerate() {
        sheet.write_with_format(0, col as u16, *title, &header).map_err(err)?;
    }
    for (i, (words, ms)) in overall.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 0, words.as_str()).map_err(err)?;
        sheet.write_number_with_format(row, 1, *ms as f64 / HOUR_MS, &hours).map_err(err)?;
        sheet.write_number_with_format(row, 2, *ms as f64 / DAY_MS, &span).map_err(err)?;
    }
    let total: i64 = overall.iter().map(|(_, ms)| ms).sum();
    let row = overall.len() as u32 + 1;
    sheet.write_with_format(row, 0, "Total", &bold).map_err(err)?;
    sheet.write_number_with_format(row, 1, total as f64 / HOUR_MS, &hours_bold).map_err(err)?;
    sheet.write_number_with_format(row, 2, total as f64 / DAY_MS, &span_bold).map_err(err)?;
    sheet.set_column_width(0, 28).map_err(err)?;

    book.save(path).map_err(err)?;
    Ok(entries.len())
}

// ─── Idle time ────────────────────────────────────────────────────────────────

/// How long since the last key press or mouse move anywhere on the computer.
#[cfg(windows)]
fn idle_ms() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `info` is a valid LASTINPUTINFO with its size filled in, as the call needs.
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return 0;
    }
    // Both count milliseconds since Windows started, and wrap around together.
    let now = unsafe { GetTickCount() };
    now.wrapping_sub(info.dwTime) as u64
}

#[cfg(not(windows))]
fn idle_ms() -> u64 {
    0
}

// ─── Commands ─────────────────────────────────────────────────────────────────

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn with_db<T>(db: &State<'_, PlannerDb>, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    f(&conn).map_err(|e| e.to_string())
}

fn changed(app: &AppHandle) {
    let _ = app.emit(EVENT_CHANGED, ());
}

#[tauri::command]
pub fn time_entries(db: State<'_, PlannerDb>, from: i64, to: i64, project_id: Option<String>) -> Result<Vec<TimeEntry>, String> {
    with_db(&db, |c| list(c, from, to, project_id.as_deref()))
}

/// A viewer's changes in a shared project would only be put back, so timing one is refused.
fn check_can_time(app: &AppHandle, project_id: Option<&str>) -> Result<(), String> {
    match project_id {
        Some(id) if crate::team_sync::viewer_in(app, id) => {
            Err("You can only look at this shared project, so you can't time work on it. Pick another, or type a name.".into())
        }
        _ => Ok(()),
    }
}

/// The names typed in instead of a project before, most recently used first.
#[tauri::command]
pub fn time_project_names(db: State<'_, PlannerDb>) -> Result<Vec<String>, String> {
    with_db(&db, names)
}

#[tauri::command]
pub fn time_running(db: State<'_, PlannerDb>) -> Result<Option<TimeEntry>, String> {
    with_db(&db, running)
}

#[tauri::command]
pub fn time_start(
    app: AppHandle,
    db: State<'_, PlannerDb>,
    description: String,
    project_id: Option<String>,
    project_name: Option<String>,
    focus_minutes: Option<i64>,
) -> Result<TimeEntry, String> {
    check_can_time(&app, project_id.as_deref())?;
    let id = Uuid::new_v4().to_string();
    let what_for = For { project_id: project_id.as_deref(), project_name: project_name.as_deref() };
    with_db(&db, |c| start(c, &id, &description, what_for, focus_minutes, now()))?;
    changed(&app);
    with_db(&db, running)?.ok_or_else(|| "The timer didn't start.".into())
}

#[tauri::command]
pub fn time_stop(app: AppHandle, db: State<'_, PlannerDb>) -> Result<(), String> {
    with_db(&db, |c| stop(c, now()))?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn time_update(
    app: AppHandle,
    db: State<'_, PlannerDb>,
    id: String,
    description: String,
    project_id: Option<String>,
    project_name: Option<String>,
) -> Result<(), String> {
    check_can_time(&app, project_id.as_deref())?;
    if !with_db(&db, |c| is_mine(c, &id))? {
        return Err("This is someone else's entry, so only they can change it.".into());
    }
    let what_for = For { project_id: project_id.as_deref(), project_name: project_name.as_deref() };
    with_db(&db, |c| update(c, &id, &description, what_for))?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn time_delete(app: AppHandle, db: State<'_, PlannerDb>, id: String) -> Result<(), String> {
    if !with_db(&db, |c| is_mine(c, &id))? {
        return Err("This is someone else's entry, so only they can delete it.".into());
    }
    with_db(&db, |c| delete(c, &id))?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn time_restore(app: AppHandle, db: State<'_, PlannerDb>, entry: TimeEntry) -> Result<(), String> {
    with_db(&db, |c| restore(c, &entry))?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn time_drop_idle(app: AppHandle, db: State<'_, PlannerDb>, idle_since: i64, keep_going: bool) -> Result<(), String> {
    let id = Uuid::new_v4().to_string();
    with_db(&db, |c| drop_idle(c, &id, idle_since, now(), keep_going))?;
    changed(&app);
    Ok(())
}

/// Saves your entries, or with `project_id` everyone's for that project, to an Excel
/// workbook at `path`. `project_names` names the projects by id, as the page knows
/// them. Returns how many entries went in.
#[tauri::command]
pub fn time_export_xlsx(
    db: State<'_, PlannerDb>,
    path: String,
    project_names: HashMap<String, String>,
    project_id: Option<String>,
) -> Result<usize, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    export_xlsx(&conn, Path::new(&path), &project_names, project_id.as_deref(), now())
}

/// How long the computer has gone without a key press or mouse move, in milliseconds.
#[tauri::command]
pub fn time_idle_ms() -> u64 {
    idle_ms()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: &str) -> For<'_> {
        For { project_id: Some(id), project_name: None }
    }

    fn db() -> Connection {
        crate::planner_db::initialize(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn starting_a_timer_stops_the_one_running() {
        let conn = db();
        start(&conn, "a", "  Write docs ", p("p1"), Some(25), 1_000).unwrap();
        start(&conn, "b", "Review", For::default(), None, 5_000).unwrap();

        let entries = list(&conn, 0, 10_000, None).unwrap();
        assert_eq!(entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!((entries[1].description.as_str(), entries[1].ended_at), ("Write docs", Some(5_000)));
        assert_eq!((entries[1].project_id.as_deref(), entries[1].focus_minutes), (Some("p1"), Some(25)));
        assert_eq!(running(&conn).unwrap().unwrap().id, "b");

        stop(&conn, 9_000).unwrap();
        assert!(running(&conn).unwrap().is_none());
        assert_eq!(list(&conn, 0, 10_000, None).unwrap()[0].ended_at, Some(9_000));
    }

    #[test]
    fn a_focus_time_of_zero_is_no_focus_time() {
        let conn = db();
        start(&conn, "a", "", For::default(), Some(0), 1_000).unwrap();
        assert_eq!(running(&conn).unwrap().unwrap().focus_minutes, None);
    }

    #[test]
    fn the_list_has_entries_that_overlap_the_range() {
        let conn = db();
        start(&conn, "before", "", For::default(), None, 0).unwrap();
        start(&conn, "across", "", For::default(), None, 50).unwrap();
        start(&conn, "inside", "", For::default(), None, 150).unwrap();
        start(&conn, "after", "", For::default(), None, 300).unwrap();
        stop(&conn, 400).unwrap();
        start(&conn, "running", "", For::default(), None, 500).unwrap();

        let ids = |from, to| list(&conn, from, to, None).unwrap().into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(100, 300), ["inside", "across"]);
        assert_eq!(ids(1_000, 2_000), ["running"]);
    }

    #[test]
    fn stopping_never_ends_before_the_start() {
        let conn = db();
        start(&conn, "a", "", For::default(), None, 1_000).unwrap();
        stop(&conn, 500).unwrap();
        assert_eq!(list(&conn, 0, 2_000, None).unwrap()[0].ended_at, Some(1_000));
    }

    #[test]
    fn idle_time_can_be_dropped_and_the_timer_kept_going() {
        let conn = db();
        start(&conn, "a", "Write docs", p("p1"), Some(25), 1_000).unwrap();
        drop_idle(&conn, "b", 4_000, 9_000, true).unwrap();
        let entries = list(&conn, 0, 10_000, None).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[1].id.as_str(), entries[1].ended_at), ("a", Some(4_000)));
        assert_eq!((entries[0].description.as_str(), entries[0].project_id.as_deref()), ("Write docs", Some("p1")));
        assert_eq!((entries[0].started_at, entries[0].ended_at), (9_000, None));

        drop_idle(&conn, "c", 9_500, 12_000, false).unwrap();
        assert!(running(&conn).unwrap().is_none());
        assert_eq!(list(&conn, 0, 20_000, None).unwrap().len(), 2);
    }

    #[test]
    fn entries_can_be_renamed_and_deleted() {
        let conn = db();
        start(&conn, "a", "Wrong", For::default(), None, 1_000).unwrap();
        update(&conn, "a", "Right", p("p2")).unwrap();
        let entry = running(&conn).unwrap().unwrap();
        assert_eq!((entry.description.as_str(), entry.project_id.as_deref()), ("Right", Some("p2")));
        delete(&conn, "a").unwrap();
        assert!(list(&conn, 0, 2_000, None).unwrap().is_empty());
        restore(&conn, &entry).unwrap();
        assert_eq!(running(&conn).unwrap().as_ref(), Some(&entry));
    }

    #[test]
    fn a_typed_name_stands_in_for_a_project() {
        let conn = db();
        let cleaning = For { project_id: None, project_name: Some("  Cleaning ") };
        start(&conn, "a", "Kitchen", cleaning, None, 1_000).unwrap();
        let entry = running(&conn).unwrap().unwrap();
        assert_eq!((entry.project_id, entry.project_name.as_deref()), (None, Some("Cleaning")));

        // A project wins over a name, and a blank name is none.
        update(&conn, "a", "Kitchen", For { project_id: Some("p1"), project_name: Some("Cleaning") }).unwrap();
        let entry = running(&conn).unwrap().unwrap();
        assert_eq!((entry.project_id.as_deref(), entry.project_name), (Some("p1"), None));
        update(&conn, "a", "Kitchen", For { project_id: None, project_name: Some("  ") }).unwrap();
        let entry = running(&conn).unwrap().unwrap();
        assert_eq!((entry.project_id, entry.project_name), (None, None));

        // Kept going after idle time, it's still for the same thing.
        update(&conn, "a", "Kitchen", cleaning).unwrap();
        drop_idle(&conn, "b", 2_000, 3_000, true).unwrap();
        assert_eq!(running(&conn).unwrap().unwrap().project_name.as_deref(), Some("Cleaning"));

        start(&conn, "c", "Groceries", For { project_id: None, project_name: Some("Errands") }, None, 4_000).unwrap();
        assert_eq!(names(&conn).unwrap(), ["Errands", "Cleaning"]);
    }

    #[test]
    fn entries_from_before_typed_names_get_the_column() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE time_entries (id TEXT PRIMARY KEY, description TEXT NOT NULL DEFAULT '', project_id TEXT,
                started_at INTEGER NOT NULL, ended_at INTEGER, focus_minutes INTEGER);
             INSERT INTO time_entries (id, description, started_at) VALUES ('old', 'Before', 5);",
        )
        .unwrap();
        create_schema(&conn).unwrap();
        create_schema(&conn).unwrap();
        let entry = running(&conn).unwrap().unwrap();
        assert_eq!((entry.description.as_str(), entry.project_name), ("Before", None));
    }

    #[test]
    fn each_day_adds_up_by_what_it_was_for() {
        let conn = db();
        let names: HashMap<String, String> = [("p1".to_string(), "Dev Toolkit".to_string())].into();
        // Midday today, so all of it is on one day wherever the computer is.
        let noon = Local::now().date_naive().and_hms_opt(12, 0, 0).unwrap();
        let t = |minutes: i64| Local.from_local_datetime(&noon).unwrap().timestamp_millis() + minutes * 60_000;
        start(&conn, "a", "Build", p("p1"), None, t(0)).unwrap();
        start(&conn, "b", "Kitchen", For { project_id: None, project_name: Some("Cleaning") }, None, t(60)).unwrap();
        start(&conn, "c", "Bathroom", For { project_id: None, project_name: Some("cleaning") }, None, t(70)).unwrap();
        start(&conn, "d", "More building", p("p1"), None, t(80)).unwrap();
        start(&conn, "e", "Thinking", For::default(), None, t(110)).unwrap();
        stop(&conn, t(115)).unwrap();

        // Oldest first, as the export reads them: a name is spelled as it was first typed.
        let mut entries = list(&conn, i64::MIN, i64::MAX, None).unwrap();
        entries.reverse();
        let rows = by_day(&entries, |e| for_group(e, &names), t(200));
        let day = noon.date();
        assert_eq!(
            rows,
            [
                (day, "Dev Toolkit".to_string(), 90 * 60_000),
                (day, "Cleaning".to_string(), 20 * 60_000),
                (day, NOTHING_IN_PARTICULAR.to_string(), 5 * 60_000),
            ]
        );
    }

    #[test]
    fn the_export_is_an_excel_workbook() {
        let conn = db();
        start(&conn, "a", "Build", p("p1"), None, 1_700_000_000_000).unwrap();
        start(&conn, "b", "Kitchen", For { project_id: None, project_name: Some("Cleaning") }, None, 1_700_003_600_000).unwrap();
        let dir = std::env::temp_dir().join(format!("time-export-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Time.xlsx");
        let names: HashMap<String, String> = [("p1".to_string(), "Dev Toolkit".to_string())].into();
        assert_eq!(export_xlsx(&conn, &path, &names, None, 1_700_007_200_000).unwrap(), 2);
        // An xlsx file is a zip of XML files: the sheets, and the words in them.
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
            text
        };
        let workbook = read("xl/workbook.xml");
        for sheet in ["Entries", "By day", "By project"] {
            assert!(workbook.contains(&format!("name=\"{sheet}\"")), "no {sheet} sheet in {workbook}");
        }
        let words = read("xl/sharedStrings.xml");
        for word in ["Build", "Kitchen", "Dev Toolkit", "Cleaning", "Running", "Day total", "Total", "You"] {
            assert!(words.contains(word), "{word} is missing from {words}");
        }
        drop(zip);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
