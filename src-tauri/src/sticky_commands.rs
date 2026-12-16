//! Sticky notes: the board's data, and the small always-on-top windows
//! notes become when they are taken off the board.
//!
//! Dragging a floating note is done here instead of in the page. A note torn off
//! the board has to keep following the mouse while the button is still held down
//! from the main window, and only this side can see the mouse outside any window.

use rusqlite::Connection;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use uuid::Uuid;

use crate::sticky_db::{self, StickyDb, StickyNote, StickyNotePatch};

const LABEL_PREFIX: &str = "sticky-note-";
/// Every window reloads its notes when this fires.
pub(crate) const EVENT_CHANGED: &str = "sticky-notes://changed";
/// Tells the main window a floating note was let go over it.
const EVENT_DROPPED: &str = "sticky-notes://dropped";
const DRAG_TICK: Duration = Duration::from_millis(8);
/// Whether the windows of notes floating when the app last closed are back.
static RESTORED: AtomicBool = AtomicBool::new(false);

fn with_db<T>(app: &AppHandle, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
    let db = app.state::<StickyDb>();
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    f(&conn).map_err(|e| e.to_string())
}

fn find_note(app: &AppHandle, id: &str) -> Result<StickyNote, String> {
    with_db(app, |c| sticky_db::get(c, id))?.ok_or_else(|| format!("No sticky note with id {id}"))
}

fn notify_changed(app: &AppHandle) {
    let _ = app.emit(EVENT_CHANGED, ());
}

fn label_for(id: &str) -> String {
    format!("{LABEL_PREFIX}{id}")
}

// ─── Mouse and screen ─────────────────────────────────────────────────────────

/// Is the primary mouse button held down right now, wherever the mouse is?
#[cfg(windows)]
fn primary_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    unsafe {
        // GetAsyncKeyState reads the physical button, so left-handed mice are swapped.
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        (GetAsyncKeyState(key.0 as i32) as u16) & 0x8000 != 0
    }
}

#[cfg(not(windows))]
fn primary_button_down() -> bool {
    false
}

/// Is `under` what you would see at (x, y) if `note` weren't there? A note let go
/// over a window that merely covers the main window, or another note, must not land
/// on it.
#[cfg(windows)]
fn is_directly_under(note: &WebviewWindow, under: &WebviewWindow, x: i32, y: i32) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowLongW, GetWindowRect, IsWindowVisible, GWL_EXSTYLE, GW_HWNDNEXT, WS_EX_TRANSPARENT,
    };

    let (Ok(note), Ok(main)) = (note.hwnd(), under.hwnd()) else {
        return false;
    };
    let main = HWND(main.0);
    let mut current = HWND(note.0);
    unsafe {
        // Top-level windows, from the note downward in stacking order.
        while let Ok(next) = GetWindow(current, GW_HWNDNEXT) {
            if next.is_invalid() {
                return false;
            }
            current = next;

            // Click-through overlays aren't really in the way.
            let click_through = GetWindowLongW(next, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0;
            if !IsWindowVisible(next).as_bool() || click_through {
                continue;
            }
            let mut rect = RECT::default();
            if GetWindowRect(next, &mut rect).is_ok()
                && x >= rect.left
                && x < rect.right
                && y >= rect.top
                && y < rect.bottom
            {
                return next == main;
            }
        }
    }
    false
}

#[cfg(not(windows))]
fn is_directly_under(_note: &WebviewWindow, _under: &WebviewWindow, _x: i32, _y: i32) -> bool {
    true
}

/// False if a saved spot is no longer on any screen (a monitor was unplugged, say).
fn is_on_a_monitor(app: &AppHandle, x: i32, y: i32) -> bool {
    let Ok(monitors) = app.available_monitors() else {
        return true;
    };
    // Check a bit inside the note, so that a sliver left on screen doesn't count.
    let (x, y) = (x + 40, y + 40);
    monitors.iter().any(|m| {
        let (pos, size) = (m.position(), m.size());
        x >= pos.x && x < pos.x + size.width as i32 && y >= pos.y && y < pos.y + size.height as i32
    })
}

/// Where a floating note goes when it isn't being dragged: its old spot if that
/// is still on a screen, otherwise next to the mouse.
fn resting_position(app: &AppHandle, note: &StickyNote) -> PhysicalPosition<i32> {
    if let (Some(x), Some(y)) = (note.win_x, note.win_y) {
        if is_on_a_monitor(app, x, y) {
            return PhysicalPosition::new(x, y);
        }
    }
    match app.cursor_position() {
        Ok(cursor) => PhysicalPosition::new(cursor.x as i32 + 20, cursor.y as i32 + 20),
        Err(_) => PhysicalPosition::new(100, 100),
    }
}

// ─── Floating windows ─────────────────────────────────────────────────────────

fn note_background(hex: &str) -> Color {
    let channel = |i: usize| hex.get(i..i + 2).and_then(|c| u8::from_str_radix(c, 16).ok());
    match (channel(1), channel(3), channel(5)) {
        (Some(r), Some(g), Some(b)) => Color(r, g, b, 255),
        _ => Color(255, 235, 130, 255),
    }
}

/// Build a note's window, still hidden so it can be placed before it is seen.
fn build_window(app: &AppHandle, note: &StickyNote) -> Result<WebviewWindow, String> {
    let window = WebviewWindowBuilder::new(app, label_for(&note.id), WebviewUrl::App("sticky-note".into()))
        .title("Sticky note")
        .inner_size(note.width, note.height)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(note.on_top)
        .background_color(note_background(&note.color))
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;

    // Alt+F4 and the like: send the note back to the board instead of losing it.
    let handle = app.clone();
    let id = note.id.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            if let Err(e) = send_to_board(&handle, &id, None) {
                log::error!("sticky note: could not return {id} to the board: {e}");
            }
        }
    });
    Ok(window)
}

/// The window a floating note shows in: its own, or for a note floating in a stack, the
/// stack's. A floating stack is one window, named after one of its notes, showing its top.
fn floating_window(app: &AppHandle, id: &str) -> Option<WebviewWindow> {
    if let Some(window) = app.get_webview_window(&label_for(id)) {
        return Some(window);
    }
    let mates = with_db(app, |c| sticky_db::floating_stack_mates(c, id)).ok()?;
    mates.iter().find_map(|mate| app.get_webview_window(&label_for(&mate.id)))
}

/// A window for a floating note, just to the right of another, or near the mouse if
/// that's off screen.
fn open_window_beside(app: &AppHandle, note: &StickyNote, beside: &WebviewWindow) -> Result<(), String> {
    let window = build_window(app, note)?;
    let scale = beside.scale_factor().unwrap_or(1.0);
    let spot = match (beside.outer_position(), beside.outer_size()) {
        (Ok(at), Ok(size)) => Some(PhysicalPosition::new(at.x + size.width as i32 + (16.0 * scale) as i32, at.y)),
        _ => None,
    };
    let position = match spot {
        Some(spot) if is_on_a_monitor(app, spot.x, spot.y) => spot,
        _ => resting_position(app, note),
    };
    window.set_position(position).map_err(|e| e.to_string())?;
    window.show().map_err(|e| e.to_string())?;
    with_db(app, |c| sticky_db::set_window_position(c, &note.id, position.x, position.y))
}

/// The same window again for another note, where the old one was. For when the note a
/// floating stack's window is named after leaves the stack.
fn reopen_window_for(app: &AppHandle, note: &StickyNote, old: &WebviewWindow) -> Result<(), String> {
    let position = old.outer_position().ok();
    let window = build_window(app, note)?;
    if let Some(position) = position {
        window.set_position(position).map_err(|e| e.to_string())?;
    }
    window.show().map_err(|e| e.to_string())
}

fn send_to_board(app: &AppHandle, id: &str, position: Option<(f64, f64)>) -> Result<(), String> {
    // Found first: once on the board, it's no longer floating with the rest of its stack.
    let window = floating_window(app, id);
    with_db(app, |c| sticky_db::set_on_board(c, id, position))?;
    if let Some(window) = window {
        window.destroy().map_err(|e| e.to_string())?;
    }
    notify_changed(app);
    Ok(())
}

#[derive(Clone, Serialize)]
struct DroppedOnMain {
    id: String,
    /// The mouse, in the main window's CSS pixels.
    x: f64,
    y: f64,
    /// Where the note was held, measured from its top-left corner.
    grab_x: f64,
    grab_y: f64,
}

/// Where to put `window` so that its content is held at the grab point. Windows
/// counts an invisible resize border as part of the window, so the window's
/// corner and the corner of what you see aren't the same place.
fn position_under_mouse(window: &WebviewWindow, cursor: PhysicalPosition<f64>, grab_x: f64, grab_y: f64) -> PhysicalPosition<i32> {
    let scale = window.scale_factor().unwrap_or(1.0);
    let (border_x, border_y) = match (window.inner_position(), window.outer_position()) {
        (Ok(inner), Ok(outer)) => (inner.x - outer.x, inner.y - outer.y),
        _ => (0, 0),
    };
    PhysicalPosition::new(
        (cursor.x - grab_x * scale).round() as i32 - border_x,
        (cursor.y - grab_y * scale).round() as i32 - border_y,
    )
}

/// Move `window` with the mouse until the button comes up, on a thread of its own.
fn follow_mouse(app: AppHandle, window: WebviewWindow, id: String, grab_x: f64, grab_y: f64) {
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            // Read the button first, so that a release can't skip the final move.
            let held = primary_button_down();
            let Ok(cursor) = app.cursor_position() else { break };
            let position = position_under_mouse(&window, cursor, grab_x, grab_y);
            if last != Some(position) && window.set_position(position).is_err() {
                return; // The note was deleted mid-drag.
            }
            last = Some(position);
            if !held {
                break;
            }
            std::thread::sleep(DRAG_TICK);
        }

        if let Some(position) = last {
            let saved = with_db(&app, |c| sticky_db::set_window_position(c, &id, position.x, position.y));
            if let Err(e) = saved {
                log::error!("sticky note: could not save the position of {id}: {e}");
            }
        }
        if !report_drop_on_main(&app, &window, &id, grab_x, grab_y) {
            match stack_on_note_under(&app, &window, &id) {
                Ok(true) => {}
                Ok(false) => {
                    let _ = window.set_focus();
                }
                Err(e) => log::error!("sticky note: could not stack {id}: {e}"),
            }
        }
        notify_changed(&app);
    });
}

/// If a floating note, or stack, was let go over another floating note, they stack: the
/// one let go goes on top, in that note's window. Returns whether it was over one.
fn stack_on_note_under(app: &AppHandle, window: &WebviewWindow, id: &str) -> Result<bool, String> {
    let Ok(cursor) = app.cursor_position() else { return Ok(false) };
    let (x, y) = (cursor.x as i32, cursor.y as i32);
    let target = app.webview_windows().into_iter().find_map(|(label, other)| {
        let target_id = label.strip_prefix(LABEL_PREFIX)?;
        if label == window.label() || !other.is_visible().unwrap_or(false) {
            return None;
        }
        let (at, size) = (other.outer_position().ok()?, other.outer_size().ok()?);
        let over = x >= at.x && y >= at.y && x < at.x + size.width as i32 && y < at.y + size.height as i32;
        (over && is_directly_under(window, &other, x, y)).then(|| (target_id.to_string(), other))
    });
    let Some((target_id, target_window)) = target else { return Ok(false) };

    let target = find_note(app, &target_id)?;
    let mut moving = with_db(app, |c| sticky_db::floating_stack_mates(c, id))?;
    moving.push(find_note(app, id)?);
    moving.sort_by_key(|n| n.z);

    // Onto its stack, or a new one if it's on its own or set aside from one.
    let (stack, mut pos) = match (&target.stack, target.spread) {
        (Some(stack), false) => {
            let mates = with_db(app, |c| sticky_db::floating_stack_mates(c, &target_id))?;
            (stack.clone(), mates.iter().chain([&target]).map(|n| n.stack_pos).max().unwrap_or(0) + 1)
        }
        _ => {
            let stack = Uuid::new_v4().to_string();
            with_db(app, |c| sticky_db::join_floating_stack(c, &target_id, &stack, 0))?;
            (stack, 1)
        }
    };
    for note in &moving {
        with_db(app, |c| sticky_db::join_floating_stack(c, &note.id, &stack, pos))?;
        pos += 1;
    }
    if let Ok(at) = target_window.outer_position() {
        with_db(app, |c| sticky_db::set_window_position(c, &target_id, at.x, at.y))?;
    }
    window.destroy().map_err(|e| e.to_string())?;
    let _ = target_window.set_focus();
    Ok(true)
}

/// If the note was let go over the main window, tell that window, which knows
/// whether the board is showing there. Returns whether it was over it.
fn report_drop_on_main(app: &AppHandle, note: &WebviewWindow, id: &str, grab_x: f64, grab_y: f64) -> bool {
    let (Some(main), Ok(cursor)) = (app.get_webview_window("main"), app.cursor_position()) else {
        return false;
    };
    if !main.is_visible().unwrap_or(false) || main.is_minimized().unwrap_or(true) {
        return false;
    }
    let (Ok(origin), Ok(size), Ok(scale)) = (main.inner_position(), main.inner_size(), main.scale_factor()) else {
        return false;
    };
    let (x, y) = (cursor.x - origin.x as f64, cursor.y - origin.y as f64);
    let inside = x >= 0.0 && y >= 0.0 && x < size.width as f64 && y < size.height as f64;
    if !inside || !is_directly_under(note, &main, cursor.x as i32, cursor.y as i32) {
        return false;
    }
    let dropped = DroppedOnMain { id: id.to_string(), x: x / scale, y: y / scale, grab_x, grab_y };
    let _ = app.emit_to("main", EVENT_DROPPED, dropped);
    true
}

/// Reopen the windows of notes that were floating when the app last closed: one for
/// each note, and one for each stack.
fn restore_windows(app: &AppHandle) -> Result<(), String> {
    let mut stacks = std::collections::HashSet::new();
    for note in with_db(app, sticky_db::list)?.iter().filter(|n| n.popped_out) {
        if let Some(stack) = &note.stack {
            if !stacks.insert(stack.clone()) {
                continue;
            }
        }
        let window = build_window(app, note)?;
        window.set_position(resting_position(app, note)).map_err(|e| e.to_string())?;
        window.show().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// After a sync: closes the windows of notes deleted on another computer, and makes sure
/// each note or stack floating here is in one window, as notes may have been stacked or
/// taken out of stacks elsewhere. Where notes float is this computer's own.
pub(crate) fn tidy_windows(app: &AppHandle) {
    // Before then, the windows of floating notes aren't meant to be there yet.
    if !RESTORED.load(Ordering::Relaxed) {
        return;
    }
    let app = app.clone();
    // Windows are made off the thread that asked, which may be a command's.
    tauri::async_runtime::spawn(async move {
        if let Err(e) = tidy(&app) {
            log::error!("sticky notes: could not tidy floating windows after a sync: {e}");
        }
    });
}

fn tidy(app: &AppHandle) -> Result<(), String> {
    let notes = with_db(app, sticky_db::list)?;
    let group_of = |note: &StickyNote| match &note.stack {
        Some(stack) if !note.spread => stack.clone(),
        _ => note.id.clone(),
    };
    let mut windowed = std::collections::HashSet::new();
    for (label, window) in app.webview_windows() {
        let Some(id) = label.strip_prefix(LABEL_PREFIX) else { continue };
        match notes.iter().find(|n| n.id == id) {
            None => window.destroy().map_err(|e| e.to_string())?,
            Some(note) if note.popped_out => {
                // Two windows showing the same stack: one is enough.
                if !windowed.insert(group_of(note)) {
                    window.destroy().map_err(|e| e.to_string())?;
                }
            }
            // On its way out or in; the command doing that looks after the window.
            Some(_) => {}
        }
    }
    for note in notes.iter().filter(|n| n.popped_out) {
        if windowed.insert(group_of(note)) {
            let window = build_window(app, note)?;
            window.set_position(resting_position(app, note)).map_err(|e| e.to_string())?;
            window.show().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

// ─── Commands ─────────────────────────────────────────────────────────────────

/// Put the notes that were floating when the app closed back on screen. The main window
/// asks for this once it's up: each note is a window of its own, and would hold it up.
#[tauri::command]
pub async fn restore_floating_sticky_notes(app: AppHandle) -> Result<(), String> {
    // The page can load again while the app is running, with the notes still there.
    if RESTORED.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    restore_windows(&app)
}

#[tauri::command]
pub fn get_sticky_notes(app: AppHandle) -> Result<Vec<StickyNote>, String> {
    with_db(&app, sticky_db::list)
}

#[tauri::command]
pub fn create_sticky_note(
    app: AppHandle,
    text: String,
    x: f64,
    y: f64,
    color: String,
    size: String,
    rotation: f64,
) -> Result<StickyNote, String> {
    sticky_db::dimensions(&size).ok_or_else(|| format!("Unknown note size: {size}"))?;
    let id = Uuid::new_v4().to_string();
    with_db(&app, |c| sticky_db::insert(c, &id, &text, &color, (x, y), &size, rotation))?;
    notify_changed(&app);
    find_note(&app, &id)
}

#[tauri::command]
pub fn update_sticky_note(app: AppHandle, id: String, patch: StickyNotePatch) -> Result<(), String> {
    let dimensions = match &patch.size {
        Some(size) => Some(sticky_db::dimensions(size).ok_or_else(|| format!("Unknown note size: {size}"))?),
        None => None,
    };
    with_db(&app, |c| sticky_db::update(c, &id, &patch))?;
    if let Some(on_top) = patch.on_top {
        // A note floating in a stack shows in the stack's window.
        if let Some(window) = floating_window(&app, &id) {
            window.set_always_on_top(on_top).map_err(|e| e.to_string())?;
        }
    }
    if let Some(window) = app.get_webview_window(&label_for(&id)) {
        if let Some((width, height)) = dimensions {
            window.set_size(LogicalSize::new(width, height)).map_err(|e| e.to_string())?;
        }
    }
    notify_changed(&app);
    Ok(())
}

// Window-creating commands must be async: a synchronous one deadlocks WebView2.
#[tauri::command]
pub async fn delete_sticky_note(app: AppHandle, id: String) -> Result<(), String> {
    let mates = with_db(&app, |c| sticky_db::floating_stack_mates(c, &id))?;
    with_db(&app, |c| sticky_db::delete(c, &id))?;
    if mates.len() == 1 {
        // One note left isn't a stack any more.
        with_db(&app, |c| sticky_db::leave_stack(c, &mates[0].id))?;
    }
    if let Some(window) = app.get_webview_window(&label_for(&id)) {
        // The rest of a floating stack stays where it was, in a window of its own.
        if let Some(next) = mates.first() {
            reopen_window_for(&app, next, &window)?;
        }
        window.destroy().map_err(|e| e.to_string())?;
    }
    notify_changed(&app);
    Ok(())
}

/// Takes a note out of a floating stack, as a floating note of its own beside it, still
/// tied to the stack so it can be stacked again.
#[tauri::command]
pub async fn take_out_of_floating_stack(app: AppHandle, id: String) -> Result<(), String> {
    let mates = with_db(&app, |c| sticky_db::floating_stack_mates(c, &id))?;
    let stack_window = floating_window(&app, &id);
    with_db(&app, |c| sticky_db::set_aside(c, &id))?;
    if let (Some(next), Some(window)) = (mates.first(), stack_window) {
        if window.label() == label_for(&id) {
            // Its window goes with it, and the rest of the stack gets one beside it.
            open_window_beside(&app, next, &window)?;
        } else {
            open_window_beside(&app, &find_note(&app, &id)?, &window)?;
        }
    }
    notify_changed(&app);
    Ok(())
}

/// Puts a note's stack back together where the note is, on the board or floating, with
/// it on top. Floating notes coming back to the board, or into its window, lose theirs.
#[tauri::command]
pub async fn stack_notes_again(app: AppHandle, id: String) -> Result<(), String> {
    let keep = floating_window(&app, &id).map(|w| w.label().to_string());
    let others = with_db(&app, |c| sticky_db::stack_again(c, &id))?;
    for other in &others {
        if let Some(window) = app.get_webview_window(&label_for(&other.id)) {
            if Some(window.label()) != keep.as_deref() {
                window.destroy().map_err(|e| e.to_string())?;
            }
        }
    }
    notify_changed(&app);
    Ok(())
}

/// Puts a floating note on top of a floating stack, like one made to continue a full note.
#[tauri::command]
pub fn add_to_floating_stack(app: AppHandle, id: String, stack: String, stack_pos: i64) -> Result<(), String> {
    with_db(&app, |c| sticky_db::join_floating_stack(c, &id, &stack, stack_pos))?;
    notify_changed(&app);
    Ok(())
}

/// Take a note off the board. With a grab point the mouse button is being held
/// down, so the new window follows the mouse until it is let go. With a spot on
/// screen, the window goes there if that's on a monitor.
#[tauri::command]
pub async fn pop_out_sticky_note(
    app: AppHandle,
    id: String,
    grab_x: Option<f64>,
    grab_y: Option<f64>,
    at_x: Option<i32>,
    at_y: Option<i32>,
) -> Result<(), String> {
    let note = find_note(&app, &id)?;
    if app.get_webview_window(&label_for(&id)).is_some() {
        return Ok(());
    }
    let window = build_window(&app, &note)?;
    with_db(&app, |c| sticky_db::set_popped_out(c, &id))?;

    match (grab_x, grab_y) {
        (Some(grab_x), Some(grab_y)) => {
            let cursor = app.cursor_position().map_err(|e| e.to_string())?;
            window.set_position(position_under_mouse(&window, cursor, grab_x, grab_y)).map_err(|e| e.to_string())?;
            window.show().map_err(|e| e.to_string())?;
            follow_mouse(app.clone(), window, id, grab_x, grab_y);
        }
        _ => {
            let position = match (at_x, at_y) {
                (Some(x), Some(y)) if is_on_a_monitor(&app, x, y) => PhysicalPosition::new(x, y),
                _ => resting_position(&app, &note),
            };
            window.set_position(position).map_err(|e| e.to_string())?;
            window.show().map_err(|e| e.to_string())?;
            window.set_focus().map_err(|e| e.to_string())?;
            with_db(&app, |c| sticky_db::set_window_position(c, &id, position.x, position.y))?;
        }
    }
    notify_changed(&app);
    Ok(())
}

/// Start moving a floating note with the mouse (the button is already down).
#[tauri::command]
pub fn start_sticky_note_drag(app: AppHandle, id: String, grab_x: f64, grab_y: f64) -> Result<(), String> {
    let window = app
        .get_webview_window(&label_for(&id))
        .ok_or_else(|| format!("Sticky note {id} has no window"))?;
    follow_mouse(app, window, id, grab_x, grab_y);
    Ok(())
}

/// Put a floating note back on the board, where it was or at (x, y).
#[tauri::command]
pub async fn return_sticky_note(app: AppHandle, id: String, x: Option<f64>, y: Option<f64>) -> Result<(), String> {
    send_to_board(&app, &id, x.zip(y))
}

/// Bring one floating note to the front, moving it if it ended up off screen.
#[tauri::command]
pub async fn focus_sticky_note(app: AppHandle, id: String) -> Result<(), String> {
    let note = find_note(&app, &id)?;
    let window = floating_window(&app, &id).ok_or_else(|| format!("Sticky note {id} has no window"))?;
    // In a floating stack, it comes to the top so it's the one showing.
    if window.label() != label_for(&id) {
        with_db(&app, |c| sticky_db::raise(c, &id))?;
        notify_changed(&app);
    }
    window.set_position(resting_position(&app, &note)).map_err(|e| e.to_string())?;
    window.show().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())
}

/// Bring every floating note to the front, moving any that ended up off screen.
#[tauri::command]
pub async fn show_floating_sticky_notes(app: AppHandle) -> Result<(), String> {
    for note in with_db(&app, sticky_db::list)?.iter().filter(|n| n.popped_out) {
        if let Some(window) = app.get_webview_window(&label_for(&note.id)) {
            window.set_position(resting_position(&app, note)).map_err(|e| e.to_string())?;
            window.show().map_err(|e| e.to_string())?;
            window.set_focus().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
