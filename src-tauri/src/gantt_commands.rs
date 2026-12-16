use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::State;
use uuid::Uuid;

use crate::gantt_db::GanttDb;

// ─── Public data structures ───────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GanttProject {
    pub id:           String,
    pub name:         String,
    pub description:  Option<String>,
    pub start_date:   String,
    pub color_scheme: String,
    pub zoom_level:   String,
    pub created_at:   String,
    pub updated_at:   String,
}

#[derive(Debug, Deserialize)]
pub struct GanttProjectInput {
    pub name:         String,
    pub description:  Option<String>,
    pub start_date:   String,
    pub color_scheme: Option<String>,
    pub zoom_level:   Option<String>,
}

/// Full project payload including all related data — returned by `get_gantt_project`.
#[derive(Debug, Serialize)]
pub struct GanttProjectDetail {
    pub project:      GanttProject,
    pub tasks:        Vec<GanttTask>,
    pub dependencies: Vec<GanttDependency>,
    pub milestones:   Vec<GanttMilestone>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GanttTask {
    pub id:             String,
    pub project_id:     String,
    pub title:          String,
    pub start_date:     String,
    pub end_date:       String,
    pub progress:       i32,
    pub color:          String,
    pub group_name:     Option<String>,
    pub sort_order:     i32,
    pub collapsed:      bool,
    pub parent_task_id: Option<String>,
    pub assigned_to:    Option<String>,
    pub notes:          Option<String>,
    pub created_at:     String,
    pub updated_at:     String,
}

#[derive(Debug, Deserialize)]
pub struct GanttTaskInput {
    pub project_id:     String,
    pub title:          String,
    pub start_date:     String,
    pub end_date:       String,
    pub progress:       Option<i32>,
    pub color:          Option<String>,
    pub group_name:     Option<String>,
    pub sort_order:     Option<i32>,
    pub collapsed:      Option<bool>,
    pub parent_task_id: Option<String>,
    pub assigned_to:    Option<String>,
    pub notes:          Option<String>,
}

/// Sparse update used in batch drag operations — only provided fields are changed.
#[derive(Debug, Deserialize)]
pub struct GanttTaskUpdate {
    pub id:         String,
    pub start_date: Option<String>,
    pub end_date:   Option<String>,
    pub progress:   Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GanttDependency {
    pub id:              String,
    pub project_id:      String,
    pub from_task_id:    String,
    pub to_task_id:      String,
    pub dependency_type: String,
}

#[derive(Debug, Deserialize)]
pub struct GanttDependencyInput {
    pub project_id:      String,
    pub from_task_id:    String,
    pub to_task_id:      String,
    pub dependency_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GanttMilestone {
    pub id:         String,
    pub project_id: String,
    pub title:      String,
    pub date:       String,
    pub color:      String,
    pub sort_order: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
pub struct GanttMilestoneInput {
    pub project_id: String,
    pub title:      String,
    pub date:       String,
    pub color:      Option<String>,
    pub sort_order: Option<i32>,
}

// ─── Private helpers ──────────────────────────────────────────────────────────

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

// ─── Row-mapping helpers ──────────────────────────────────────────────────────

fn row_to_project(row: &rusqlite::Row) -> rusqlite::Result<GanttProject> {
    Ok(GanttProject {
        id:           row.get(0)?,
        name:         row.get(1)?,
        description:  row.get(2)?,
        start_date:   row.get(3)?,
        color_scheme: row.get(4)?,
        zoom_level:   row.get(5)?,
        created_at:   row.get(6)?,
        updated_at:   row.get(7)?,
    })
}

fn row_to_task(row: &rusqlite::Row) -> rusqlite::Result<GanttTask> {
    Ok(GanttTask {
        id:             row.get(0)?,
        project_id:     row.get(1)?,
        title:          row.get(2)?,
        start_date:     row.get(3)?,
        end_date:       row.get(4)?,
        progress:       row.get(5)?,
        color:          row.get(6)?,
        group_name:     row.get(7)?,
        sort_order:     row.get(8)?,
        collapsed:      row.get::<_, i32>(9)? != 0,
        parent_task_id: row.get(10)?,
        assigned_to:    row.get(11)?,
        notes:          row.get(12)?,
        created_at:     row.get(13)?,
        updated_at:     row.get(14)?,
    })
}

fn row_to_dependency(row: &rusqlite::Row) -> rusqlite::Result<GanttDependency> {
    Ok(GanttDependency {
        id:              row.get(0)?,
        project_id:      row.get(1)?,
        from_task_id:    row.get(2)?,
        to_task_id:      row.get(3)?,
        dependency_type: row.get(4)?,
    })
}

fn row_to_milestone(row: &rusqlite::Row) -> rusqlite::Result<GanttMilestone> {
    Ok(GanttMilestone {
        id:         row.get(0)?,
        project_id: row.get(1)?,
        title:      row.get(2)?,
        date:       row.get(3)?,
        color:      row.get(4)?,
        sort_order: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

// ─── Cycle detection ──────────────────────────────────────────────────────────

/// DFS-based cycle detection over a directed dependency graph.
/// Returns one warning string per back-edge (cycle detected).
fn detect_cycles(
    task_ids: &[String],
    edges: &[(String, String)],
) -> Vec<String> {
    // Build adjacency list: from_task_id → [to_task_id, ...]
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for id in task_ids {
        adj.entry(id.as_str()).or_default();
    }
    for (from, to) in edges {
        adj.entry(from.as_str()).or_default().push(to.as_str());
    }

    // 0 = unvisited, 1 = in current path, 2 = done
    let mut color: HashMap<&str, u8> = task_ids.iter().map(|id| (id.as_str(), 0u8)).collect();
    let mut warnings = Vec::new();

    for start in task_ids {
        if *color.get(start.as_str()).unwrap_or(&0) != 0 {
            continue;
        }
        // Iterative DFS: stack holds (node, index into neighbor list)
        let mut stack: Vec<(&str, usize)> = vec![(start.as_str(), 0)];
        color.insert(start.as_str(), 1);

        while let Some((node, idx)) = stack.last().copied() {
            let neighbors: Vec<&str> = adj
                .get(node)
                .cloned()
                .unwrap_or_default();

            if idx < neighbors.len() {
                // Advance the index on the top frame
                stack.last_mut().unwrap().1 += 1;
                let next = neighbors[idx];
                match color.get(next).copied().unwrap_or(0) {
                    1 => {
                        // Back-edge → cycle
                        warnings.push(format!(
                            "Circular dependency detected: task '{}' → task '{}'",
                            node, next
                        ));
                    }
                    0 => {
                        color.insert(next, 1);
                        stack.push((next, 0));
                    }
                    _ => {} // already finished, safe
                }
            } else {
                // All neighbors explored
                color.insert(node, 2);
                stack.pop();
            }
        }
    }

    warnings
}

// ─── The Planner's calendar ───────────────────────────────────────────────────

/// A task or milestone as the calendar shows it. A milestone starts and ends on its date.
#[derive(Debug, Serialize)]
pub struct GanttCalendarItem {
    pub kind:         &'static str,
    pub id:           String,
    pub project_id:   String,
    pub project_name: String,
    pub title:        String,
    pub start_date:   String,
    pub end_date:     String,
    pub color:        String,
    pub progress:     i32,
}

/// Every task and milestone, in any project, that falls within these days.
fn calendar_items(conn: &rusqlite::Connection, start: &str, end: &str) -> rusqlite::Result<Vec<GanttCalendarItem>> {
    let mut items = Vec::new();

    let mut tasks = conn.prepare(
        "SELECT t.id, t.project_id, p.name, t.title, t.start_date, t.end_date, t.color, t.progress
         FROM   gantt_tasks t JOIN gantt_projects p ON p.id = t.project_id
         WHERE  t.start_date <= ?2 AND t.end_date >= ?1
         ORDER  BY t.start_date, t.sort_order",
    )?;
    for item in tasks.query_map(params![start, end], |row| {
        Ok(GanttCalendarItem {
            kind:         "task",
            id:           row.get(0)?,
            project_id:   row.get(1)?,
            project_name: row.get(2)?,
            title:        row.get(3)?,
            start_date:   row.get(4)?,
            end_date:     row.get(5)?,
            color:        row.get(6)?,
            progress:     row.get(7)?,
        })
    })? {
        items.push(item?);
    }

    let mut milestones = conn.prepare(
        "SELECT m.id, m.project_id, p.name, m.title, m.date, m.color
         FROM   gantt_milestones m JOIN gantt_projects p ON p.id = m.project_id
         WHERE  m.date >= ?1 AND m.date <= ?2
         ORDER  BY m.date, m.sort_order",
    )?;
    for item in milestones.query_map(params![start, end], |row| {
        let date: String = row.get(4)?;
        Ok(GanttCalendarItem {
            kind:         "milestone",
            id:           row.get(0)?,
            project_id:   row.get(1)?,
            project_name: row.get(2)?,
            title:        row.get(3)?,
            start_date:   date.clone(),
            end_date:     date,
            color:        row.get(5)?,
            progress:     0,
        })
    })? {
        items.push(item?);
    }

    Ok(items)
}

#[tauri::command]
pub fn get_gantt_calendar_items(
    state: State<'_, GanttDb>,
    start_date: String,
    end_date: String,
) -> Result<Vec<GanttCalendarItem>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    calendar_items(&conn, &start_date, &end_date).map_err(|e| e.to_string())
}

// ─── Project commands ─────────────────────────────────────────────────────────

/// Returns all projects ordered by created_at.
#[tauri::command]
pub fn get_gantt_projects(
    state: State<'_, GanttDb>,
) -> Result<Vec<GanttProject>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, name, description, start_date, color_scheme, zoom_level,
                    created_at, updated_at
             FROM   gantt_projects
             ORDER  BY created_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_project)
        .map_err(|e| e.to_string())?;
    rows.map(|r| r.map_err(|e| e.to_string())).collect()
}

/// Returns a single project with all of its tasks, dependencies, and milestones.
#[tauri::command]
pub fn get_gantt_project(
    state: State<'_, GanttDb>,
    id: String,
) -> Result<GanttProjectDetail, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;

    let project = conn
        .query_row(
            "SELECT id, name, description, start_date, color_scheme, zoom_level,
                    created_at, updated_at
             FROM   gantt_projects
             WHERE  id = ?1",
            params![id],
            row_to_project,
        )
        .map_err(|e| e.to_string())?;

    let tasks = {
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, title, start_date, end_date, progress, color,
                        group_name, sort_order, collapsed, parent_task_id,
                        assigned_to, notes, created_at, updated_at
                 FROM   gantt_tasks
                 WHERE  project_id = ?1
                 ORDER  BY sort_order ASC",
            )
            .map_err(|e| e.to_string())?;
        let x = stmt.query_map(params![id], row_to_task)
            .map_err(|e| e.to_string())?
            .map(|r| r.map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        x
    };

    let dependencies = {
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, from_task_id, to_task_id, dependency_type
                 FROM   gantt_dependencies
                 WHERE  project_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let x = stmt.query_map(params![id], row_to_dependency)
            .map_err(|e| e.to_string())?
            .map(|r| r.map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        x
    };

    let milestones = {
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, title, date, color, sort_order,
                        created_at, updated_at
                 FROM   gantt_milestones
                 WHERE  project_id = ?1
                 ORDER  BY date ASC, sort_order ASC",
            )
            .map_err(|e| e.to_string())?;
        let x = stmt.query_map(params![id], row_to_milestone)
            .map_err(|e| e.to_string())?
            .map(|r| r.map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        x
    };

    Ok(GanttProjectDetail { project, tasks, dependencies, milestones })
}

/// Creates a new project and returns it.
#[tauri::command]
pub fn create_gantt_project(
    state: State<'_, GanttDb>,
    project: GanttProjectInput,
) -> Result<GanttProject, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let id  = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO gantt_projects
             (id, name, description, start_date, color_scheme, zoom_level,
              created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![
            id,
            project.name,
            project.description,
            project.start_date,
            project.color_scheme.unwrap_or_else(|| "default".into()),
            project.zoom_level.unwrap_or_else(|| "weeks".into()),
            now,
        ],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, name, description, start_date, color_scheme, zoom_level,
                created_at, updated_at
         FROM   gantt_projects
         WHERE  id = ?1",
        params![id],
        row_to_project,
    )
    .map_err(|e| e.to_string())
}

/// Updates a project's metadata and returns the updated record.
#[tauri::command]
pub fn update_gantt_project(
    state: State<'_, GanttDb>,
    id: String,
    project: GanttProjectInput,
) -> Result<GanttProject, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let now  = now_iso();
    conn.execute(
        "UPDATE gantt_projects
         SET    name         = ?2,
                description  = ?3,
                start_date   = ?4,
                color_scheme = ?5,
                zoom_level   = ?6,
                updated_at   = ?7
         WHERE  id = ?1",
        params![
            id,
            project.name,
            project.description,
            project.start_date,
            project.color_scheme.unwrap_or_else(|| "default".into()),
            project.zoom_level.unwrap_or_else(|| "weeks".into()),
            now,
        ],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, name, description, start_date, color_scheme, zoom_level,
                created_at, updated_at
         FROM   gantt_projects
         WHERE  id = ?1",
        params![id],
        row_to_project,
    )
    .map_err(|e| e.to_string())
}

/// Deletes a project and all its tasks, dependencies, and milestones (via CASCADE).
#[tauri::command]
pub fn delete_gantt_project(
    state: State<'_, GanttDb>,
    id: String,
) -> Result<(), String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM gantt_projects WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ─── Task commands ────────────────────────────────────────────────────────────

/// Returns all tasks for a project, ordered by sort_order.
#[tauri::command]
pub fn get_gantt_tasks(
    state: State<'_, GanttDb>,
    project_id: String,
) -> Result<Vec<GanttTask>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, project_id, title, start_date, end_date, progress, color,
                    group_name, sort_order, collapsed, parent_task_id,
                    assigned_to, notes, created_at, updated_at
             FROM   gantt_tasks
             WHERE  project_id = ?1
             ORDER  BY sort_order ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![project_id], row_to_task)
        .map_err(|e| e.to_string())?;
    rows.map(|r| r.map_err(|e| e.to_string())).collect()
}

/// Creates a new task and returns it.
#[tauri::command]
pub fn create_gantt_task(
    state: State<'_, GanttDb>,
    task: GanttTaskInput,
) -> Result<GanttTask, String> {
    let conn      = state.0.lock().map_err(|e| e.to_string())?;
    let id        = new_id();
    let now       = now_iso();
    let progress  = task.progress.unwrap_or(0).clamp(0, 100);
    let color     = task.color.unwrap_or_else(|| "#3b82f6".into());
    let order     = task.sort_order.unwrap_or(0);
    let collapsed = task.collapsed.unwrap_or(false) as i32;

    conn.execute(
        "INSERT INTO gantt_tasks
             (id, project_id, title, start_date, end_date, progress, color,
              group_name, sort_order, collapsed, parent_task_id,
              assigned_to, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
        params![
            id, task.project_id, task.title,
            task.start_date, task.end_date,
            progress, color,
            task.group_name, order, collapsed, task.parent_task_id,
            task.assigned_to, task.notes, now,
        ],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, title, start_date, end_date, progress, color,
                group_name, sort_order, collapsed, parent_task_id,
                assigned_to, notes, created_at, updated_at
         FROM   gantt_tasks
         WHERE  id = ?1",
        params![id],
        row_to_task,
    )
    .map_err(|e| e.to_string())
}

/// Fully replaces a task's fields and returns the updated record.
#[tauri::command]
pub fn update_gantt_task(
    state: State<'_, GanttDb>,
    id: String,
    task: GanttTaskInput,
) -> Result<GanttTask, String> {
    let conn      = state.0.lock().map_err(|e| e.to_string())?;
    let now       = now_iso();
    let progress  = task.progress.unwrap_or(0).clamp(0, 100);
    let color     = task.color.unwrap_or_else(|| "#3b82f6".into());
    let order     = task.sort_order.unwrap_or(0);
    let collapsed = task.collapsed.unwrap_or(false) as i32;

    if let Some(parent) = &task.parent_task_id {
        if under(&conn, parent, &id).map_err(|e| e.to_string())? {
            return Err("A task can't go under itself or one of its own subtasks.".into());
        }
    }

    conn.execute(
        "UPDATE gantt_tasks
         SET    project_id     = ?2,
                title          = ?3,
                start_date     = ?4,
                end_date       = ?5,
                progress       = ?6,
                color          = ?7,
                group_name     = ?8,
                sort_order     = ?9,
                collapsed      = ?10,
                parent_task_id = ?11,
                assigned_to    = ?12,
                notes          = ?13,
                updated_at     = ?14
         WHERE  id = ?1",
        params![
            id, task.project_id, task.title,
            task.start_date, task.end_date,
            progress, color,
            task.group_name, order, collapsed, task.parent_task_id,
            task.assigned_to, task.notes, now,
        ],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, title, start_date, end_date, progress, color,
                group_name, sort_order, collapsed, parent_task_id,
                assigned_to, notes, created_at, updated_at
         FROM   gantt_tasks
         WHERE  id = ?1",
        params![id],
        row_to_task,
    )
    .map_err(|e| e.to_string())
}

/// Deletes a task (and any child tasks / dependencies via CASCADE).
#[tauri::command]
pub fn delete_gantt_task(
    state: State<'_, GanttDb>,
    id: String,
) -> Result<Vec<String>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    delete_task(&conn, &id).map_err(|e| e.to_string())
}

/// The task and its subtasks, at any depth. UNION rather than UNION ALL, so a
/// loop of parents can't go on forever.
const TASK_TREE: &str = "WITH RECURSIVE tree(id) AS (
        SELECT ?1
        UNION
        SELECT t.id FROM gantt_tasks t JOIN tree ON t.parent_task_id = tree.id
    )";

/// Whether `task` is `ancestor` itself or one of its subtasks, at any depth.
/// Putting `ancestor` under such a task would make a loop of parents.
pub(crate) fn under(conn: &rusqlite::Connection, task: &str, ancestor: &str) -> rusqlite::Result<bool> {
    conn.query_row(&format!("{TASK_TREE} SELECT EXISTS (SELECT 1 FROM tree WHERE id = ?2)"), [ancestor, task], |r| r.get(0))
}

/// Deletes a task with its subtasks, at any depth, and gives back the ids that
/// went. A subtask points at its parent without ON DELETE, so SQLite refuses to
/// delete a parent on its own; one statement deleting them all is allowed, as
/// the links are checked when it ends. Their dependencies go with them (ON
/// DELETE CASCADE), and each deleted row is a deletion to sync.
pub(crate) fn delete_task(conn: &rusqlite::Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let ids: Vec<String> = conn
        .prepare(&format!("{TASK_TREE} SELECT gantt_tasks.id FROM gantt_tasks JOIN tree ON tree.id = gantt_tasks.id"))?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    conn.execute(&format!("{TASK_TREE} DELETE FROM gantt_tasks WHERE id IN tree"), [id])?;
    Ok(ids)
}

/// Assigns consecutive sort_order values (0, 1, 2 …) to the supplied task IDs.
#[tauri::command]
pub fn reorder_gantt_tasks(
    state: State<'_, GanttDb>,
    task_ids: Vec<String>,
) -> Result<(), String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    for (i, id) in task_ids.iter().enumerate() {
        conn.execute(
            "UPDATE gantt_tasks SET sort_order = ?2 WHERE id = ?1",
            params![id, i as i32],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Applies sparse date / progress patches to multiple tasks in one round trip.
/// Only non-`None` fields are updated. Returns the updated tasks.
#[tauri::command]
pub fn batch_update_gantt_tasks(
    state: State<'_, GanttDb>,
    updates: Vec<GanttTaskUpdate>,
) -> Result<Vec<GanttTask>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let now  = now_iso();
    let mut updated_ids: Vec<String> = Vec::with_capacity(updates.len());

    for upd in &updates {
        // Build a targeted UPDATE that only touches supplied fields.
        if let Some(ref sd) = upd.start_date {
            conn.execute(
                "UPDATE gantt_tasks SET start_date = ?2, updated_at = ?3 WHERE id = ?1",
                params![upd.id, sd, now],
            )
            .map_err(|e| e.to_string())?;
        }
        if let Some(ref ed) = upd.end_date {
            conn.execute(
                "UPDATE gantt_tasks SET end_date = ?2, updated_at = ?3 WHERE id = ?1",
                params![upd.id, ed, now],
            )
            .map_err(|e| e.to_string())?;
        }
        if let Some(p) = upd.progress {
            let p = p.clamp(0, 100);
            conn.execute(
                "UPDATE gantt_tasks SET progress = ?2, updated_at = ?3 WHERE id = ?1",
                params![upd.id, p, now],
            )
            .map_err(|e| e.to_string())?;
        }
        updated_ids.push(upd.id.clone());
    }

    // Re-fetch and return every touched task.
    let mut result = Vec::with_capacity(updated_ids.len());
    for id in &updated_ids {
        let task = conn
            .query_row(
                "SELECT id, project_id, title, start_date, end_date, progress, color,
                        group_name, sort_order, collapsed, parent_task_id,
                        assigned_to, notes, created_at, updated_at
                 FROM   gantt_tasks
                 WHERE  id = ?1",
                params![id],
                row_to_task,
            )
            .map_err(|e| e.to_string())?;
        result.push(task);
    }
    Ok(result)
}

// ─── Dependency commands ──────────────────────────────────────────────────────

/// Returns all dependencies for a project.
#[tauri::command]
pub fn get_gantt_dependencies(
    state: State<'_, GanttDb>,
    project_id: String,
) -> Result<Vec<GanttDependency>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, project_id, from_task_id, to_task_id, dependency_type
             FROM   gantt_dependencies
             WHERE  project_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![project_id], row_to_dependency)
        .map_err(|e| e.to_string())?;
    rows.map(|r| r.map_err(|e| e.to_string())).collect()
}

/// Creates a dependency link between two tasks and returns the new record.
/// Returns an error if the dependency would immediately create a cycle.
#[tauri::command]
pub fn create_gantt_dependency(
    state: State<'_, GanttDb>,
    dep: GanttDependencyInput,
) -> Result<GanttDependency, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;

    // Pre-flight cycle check: fetch existing deps + the proposed one, then validate.
    let existing_edges: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT from_task_id, to_task_id
                 FROM   gantt_dependencies
                 WHERE  project_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let x = stmt.query_map(params![dep.project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .map(|r| r.map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
        x
    };

    let task_ids: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT id FROM gantt_tasks WHERE project_id = ?1")
            .map_err(|e| e.to_string())?;
        let x = stmt.query_map(params![dep.project_id], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .map(|r| r.map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        x
    };

    let mut trial_edges = existing_edges;
    trial_edges.push((dep.from_task_id.clone(), dep.to_task_id.clone()));

    let warnings = detect_cycles(&task_ids, &trial_edges);
    if !warnings.is_empty() {
        return Err(warnings.join("; "));
    }

    let id  = new_id();
    let dep_type = dep
        .dependency_type
        .unwrap_or_else(|| "finish_to_start".into());

    conn.execute(
        "INSERT INTO gantt_dependencies
             (id, project_id, from_task_id, to_task_id, dependency_type)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, dep.project_id, dep.from_task_id, dep.to_task_id, dep_type],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, from_task_id, to_task_id, dependency_type
         FROM   gantt_dependencies
         WHERE  id = ?1",
        params![id],
        row_to_dependency,
    )
    .map_err(|e| e.to_string())
}

/// Deletes a dependency link by ID.
#[tauri::command]
pub fn delete_gantt_dependency(
    state: State<'_, GanttDb>,
    id: String,
) -> Result<(), String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM gantt_dependencies WHERE id = ?1",
        params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Scans all dependencies in a project and returns human-readable cycle warnings.
/// Returns an empty list when the graph is acyclic.
#[tauri::command]
pub fn validate_dependencies(
    state: State<'_, GanttDb>,
    project_id: String,
) -> Result<Vec<String>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;

    let task_ids: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT id FROM gantt_tasks WHERE project_id = ?1")
            .map_err(|e| e.to_string())?;
        let x = stmt.query_map(params![project_id], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .map(|r| r.map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        x
    };

    let edges: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT from_task_id, to_task_id
                 FROM   gantt_dependencies
                 WHERE  project_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let x = stmt.query_map(params![project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .map(|r| r.map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
        x
    };

    Ok(detect_cycles(&task_ids, &edges))
}

// ─── Milestone commands ───────────────────────────────────────────────────────

/// Returns all milestones for a project ordered by date.
#[tauri::command]
pub fn get_gantt_milestones(
    state: State<'_, GanttDb>,
    project_id: String,
) -> Result<Vec<GanttMilestone>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, project_id, title, date, color, sort_order,
                    created_at, updated_at
             FROM   gantt_milestones
             WHERE  project_id = ?1
             ORDER  BY date ASC, sort_order ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![project_id], row_to_milestone)
        .map_err(|e| e.to_string())?;
    rows.map(|r| r.map_err(|e| e.to_string())).collect()
}

/// Creates a new milestone and returns it.
#[tauri::command]
pub fn create_gantt_milestone(
    state: State<'_, GanttDb>,
    milestone: GanttMilestoneInput,
) -> Result<GanttMilestone, String> {
    let conn  = state.0.lock().map_err(|e| e.to_string())?;
    let id    = new_id();
    let now   = now_iso();
    let color = milestone.color.unwrap_or_else(|| "#f59e0b".into());
    let order = milestone.sort_order.unwrap_or(0);

    conn.execute(
        "INSERT INTO gantt_milestones
             (id, project_id, title, date, color, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, milestone.project_id, milestone.title,
                milestone.date, color, order, now],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, title, date, color, sort_order, created_at, updated_at
         FROM   gantt_milestones
         WHERE  id = ?1",
        params![id],
        row_to_milestone,
    )
    .map_err(|e| e.to_string())
}

/// Updates a milestone's fields and returns the updated record.
#[tauri::command]
pub fn update_gantt_milestone(
    state: State<'_, GanttDb>,
    id: String,
    milestone: GanttMilestoneInput,
) -> Result<GanttMilestone, String> {
    let conn  = state.0.lock().map_err(|e| e.to_string())?;
    let now   = now_iso();
    let color = milestone.color.unwrap_or_else(|| "#f59e0b".into());
    let order = milestone.sort_order.unwrap_or(0);

    conn.execute(
        "UPDATE gantt_milestones
         SET    project_id = ?2,
                title      = ?3,
                date       = ?4,
                color      = ?5,
                sort_order = ?6,
                updated_at = ?7
         WHERE  id = ?1",
        params![id, milestone.project_id, milestone.title,
                milestone.date, color, order, now],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, title, date, color, sort_order, created_at, updated_at
         FROM   gantt_milestones
         WHERE  id = ?1",
        params![id],
        row_to_milestone,
    )
    .map_err(|e| e.to_string())
}

/// Deletes a milestone by ID.
#[tauri::command]
pub fn delete_gantt_milestone(
    state: State<'_, GanttDb>,
    id: String,
) -> Result<(), String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM gantt_milestones WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod calendar_tests {
    use super::*;
    use std::path::Path;

    fn db() -> rusqlite::Connection {
        let conn = crate::gantt_db::initialize(Path::new(":memory:")).unwrap();
        conn.execute_batch(
            "INSERT INTO gantt_projects (id, name, start_date) VALUES ('p', 'Launch', '2026-03-01');
             INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, progress, color)
                 VALUES ('before', 'p', 'Ends the day before', '2026-02-20', '2026-02-28', 0, '#111111'),
                        ('touch',  'p', 'Ends on the first',   '2026-02-20', '2026-03-01', 50, '#222222'),
                        ('within', 'p', 'Inside',              '2026-03-10', '2026-03-12', 100, '#333333'),
                        ('after',  'p', 'Starts the day after','2026-04-01', '2026-04-05', 0, '#444444');
             INSERT INTO gantt_milestones (id, project_id, title, date, color)
                 VALUES ('in',  'p', 'Ship', '2026-03-31', '#555555'),
                        ('out', 'p', 'Late', '2026-04-01', '#666666');",
        )
        .unwrap();
        conn
    }

    #[test]
    fn only_items_touching_the_days_come_back() {
        let items = calendar_items(&db(), "2026-03-01", "2026-03-31").unwrap();
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["touch", "within", "in"]);
    }

    #[test]
    fn an_item_carries_its_project_and_a_milestone_is_one_day() {
        let items = calendar_items(&db(), "2026-03-01", "2026-03-31").unwrap();
        assert_eq!(items[0].project_name, "Launch");
        assert_eq!(items[0].progress, 50);
        let milestone = items.iter().find(|item| item.kind == "milestone").unwrap();
        assert_eq!((milestone.start_date.as_str(), milestone.end_date.as_str()), ("2026-03-31", "2026-03-31"));
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;
    use std::path::Path;

    fn db() -> rusqlite::Connection {
        let conn = crate::gantt_db::initialize(Path::new(":memory:")).unwrap();
        conn.execute_batch(
            "INSERT INTO gantt_projects (id, name, start_date) VALUES ('p', 'Launch', '2026-03-01');
             INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, parent_task_id) VALUES
                 ('parent', 'p', 'Parent', '2026-03-01', '2026-03-10', NULL),
                 ('child', 'p', 'Child', '2026-03-01', '2026-03-05', 'parent'),
                 ('grandchild', 'p', 'Grandchild', '2026-03-01', '2026-03-02', 'child'),
                 ('other', 'p', 'Other', '2026-03-11', '2026-03-20', NULL);
             INSERT INTO gantt_dependencies (id, project_id, from_task_id, to_task_id) VALUES ('d', 'p', 'child', 'other');",
        )
        .unwrap();
        conn
    }

    fn left(conn: &rusqlite::Connection, table: &str) -> Vec<String> {
        conn.prepare(&format!("SELECT id FROM {table} ORDER BY id"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    #[test]
    fn deleting_a_parent_task_deletes_its_subtasks_at_any_depth() {
        let conn = db();
        let mut gone = delete_task(&conn, "parent").unwrap();
        gone.sort();
        assert_eq!(gone, ["child", "grandchild", "parent"]);
        assert_eq!(left(&conn, "gantt_tasks"), ["other"]);
        assert!(left(&conn, "gantt_dependencies").is_empty());
    }

    #[test]
    fn a_parent_task_on_its_own_cant_be_deleted() {
        // Why delete_task deletes the subtasks in the same statement.
        let conn = db();
        let error = conn.execute("DELETE FROM gantt_tasks WHERE id = 'parent'", []).unwrap_err();
        assert!(error.to_string().contains("FOREIGN KEY"), "{error}");
    }

    #[test]
    fn deleting_a_subtask_leaves_its_parent() {
        let conn = db();
        assert_eq!(delete_task(&conn, "grandchild").unwrap(), ["grandchild"]);
        assert_eq!(left(&conn, "gantt_tasks"), ["child", "other", "parent"]);
    }

    #[test]
    fn each_deleted_task_is_a_deletion_to_sync() {
        let conn = db();
        delete_task(&conn, "child").unwrap();
        let mut gone: Vec<(String, String)> = conn
            .prepare("SELECT tbl, row_key FROM sync_tombstones ORDER BY tbl, row_key")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        gone.sort();
        let expected = [("gantt_dependencies", "d"), ("gantt_tasks", "child"), ("gantt_tasks", "grandchild")];
        assert_eq!(gone, expected.map(|(t, k)| (t.to_string(), k.to_string())));
    }

    #[test]
    fn a_task_is_under_itself_and_its_parents() {
        let conn = db();
        for (task, ancestor) in [("parent", "parent"), ("child", "parent"), ("grandchild", "parent"), ("grandchild", "child")] {
            assert!(under(&conn, task, ancestor).unwrap(), "{task} under {ancestor}");
        }
        for (task, ancestor) in [("parent", "child"), ("child", "grandchild"), ("other", "parent"), ("parent", "other")] {
            assert!(!under(&conn, task, ancestor).unwrap(), "{task} not under {ancestor}");
        }
    }

    #[test]
    fn a_task_that_isnt_there_deletes_nothing() {
        let conn = db();
        assert!(delete_task(&conn, "nope").unwrap().is_empty());
        assert_eq!(left(&conn, "gantt_tasks").len(), 4);
    }
}
