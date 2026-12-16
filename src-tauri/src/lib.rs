mod terminal;
mod ffmpeg;
mod files;
mod file_settings;
mod fonts;
mod planner_db;
mod planner_commands;
mod gantt_db;
mod gantt_commands;
mod sticky_db;
mod time_tracker;
mod project_db;
mod local_data;
mod sync_track;
mod team_history;
mod team_live;
mod team_notify;
mod team_share;
mod sync_store;
mod data_backup;
mod sticky_commands;
mod sql_client;
mod vault;
mod backup;
mod git;
mod git_history;
mod sysmon;
mod ports;
mod storage;
mod projects;
mod search;
mod eyedropper;
mod screenshot;
mod open_with;
mod recycle_bin;
mod api_request;
mod docker;
mod logs;
mod folder_watch;
mod audio_edit;
mod video_edit;
mod team_server;
mod team_sync;
mod vault_sync;

use log::{debug, error, info};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::image::Image;
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

/// Bring the main window back from the tray (or from minimized) and focus it.
fn show_main_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Global flag the frontend can flip via the `set_close_to_tray` command.
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);

#[tauri::command]
fn set_close_to_tray(enabled: bool) {
    CLOSE_TO_TRAY.store(enabled, Ordering::Relaxed);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(terminal::TerminalState::default())
        .manage(sql_client::SqlState::default())
        .manage(logs::LogState::default())
        .manage(folder_watch::FolderWatch::default())
        .plugin(
            tauri_plugin_log::Builder::new()
                .targets([
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                        file_name: None,
                    }),
                ])
                .level(log::LevelFilter::Debug)
                .build(),
        )
        .setup(|app| {
            info!("setup: starting");

            // Older builds wrote video previews and thumbnails to %TEMP% and never
            // cleaned them up. They now live in the app's cache folder, so drop the old ones.
            std::thread::spawn(|| {
                for name in ["dev-toolkit-previews", "dev-toolkit-thumbs"] {
                    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(name));
                }
            });

            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| { error!("setup: app_data_dir() failed: {e}"); e })?;
            info!("setup: app_data_dir = {:?}", data_dir);

            debug!("setup: creating app data directory");
            std::fs::create_dir_all(&data_dir)
                .map_err(|e| { error!("setup: create_dir_all({:?}) failed: {e}", data_dir); e })?;
            debug!("setup: app data directory ready");

            let planner_path = data_dir.join("planner.db");
            debug!("setup: initializing planner DB at {:?}", planner_path);
            let conn = planner_db::initialize(&planner_path)
                .map_err(|e| { error!("setup: planner_db::initialize failed: {e}"); e })?;
            app.manage(planner_db::PlannerDb(std::sync::Mutex::new(conn)));
            info!("setup: planner DB initialized");

            let gantt_path = data_dir.join("gantt.db");
            debug!("setup: initializing gantt DB at {:?}", gantt_path);
            let gconn = gantt_db::initialize(&gantt_path)
                .map_err(|e| { error!("setup: gantt_db::initialize failed: {e}"); e })?;
            app.manage(gantt_db::GanttDb(std::sync::Mutex::new(gconn)));
            info!("setup: gantt DB initialized");

            let sticky_path = data_dir.join("sticky_notes.db");
            debug!("setup: initializing sticky notes DB at {:?}", sticky_path);
            let sconn = sticky_db::initialize(&sticky_path)
                .map_err(|e| { error!("setup: sticky_db::initialize failed: {e}"); e })?;
            app.manage(sticky_db::StickyDb(std::sync::Mutex::new(sconn)));
            info!("setup: sticky notes DB initialized");

            let projects_path = data_dir.join("projects.db");
            debug!("setup: initializing projects DB at {:?}", projects_path);
            let pconn = project_db::initialize(&projects_path)
                .map_err(|e| { error!("setup: project_db::initialize failed: {e}"); e })?;
            app.manage(project_db::ProjectDb(std::sync::Mutex::new(pconn)));
            info!("setup: projects DB initialized");

            // Syncs projects.db with the team server once the page names one.
            let team_sync = team_sync::TeamSync::default();
            app.manage(team_sync.clone());
            team_live::start(app.handle().clone(), team_sync.clone());
            team_sync::start(app.handle().clone(), team_sync);

            let data_path = data_dir.join("toolkit.db");
            debug!("setup: initializing saved data DB at {:?}", data_path);
            let dconn = local_data::initialize(&data_path)
                .map_err(|e| { error!("setup: local_data::initialize failed: {e}"); e })?;
            app.manage(local_data::LocalData(std::sync::Mutex::new(dconn)));
            info!("setup: saved data DB initialized");

            // ── System tray ──────────────────────────────────────────────
            let show_item = MenuItemBuilder::with_id("show", "Show").build(app)?;
            let hide_item = MenuItemBuilder::with_id("hide", "Hide").build(app)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit_item = MenuItemBuilder::with_id("quit", "Quit").build(app)?;

            let tray_menu = MenuBuilder::new(app)
                .item(&show_item)
                .item(&hide_item)
                .item(&separator)
                .item(&quit_item)
                .build()?;

            let tray_icon =
                Image::from_bytes(include_bytes!("../icons/tray-icon.png"))
                    .unwrap_or_else(|_| {
                        Image::from_bytes(include_bytes!("../icons/32x32.png"))
                            .expect("fallback icon must be a valid PNG")
                    });

            let _tray = TrayIconBuilder::new()
                .icon(tray_icon)
                .tooltip("Dev Toolkit")
                .menu(&tray_menu)
                // Right-click opens the menu; left-click just shows the window. With the
                // menu on left-click too, the menu and the window fought over focus.
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main_window(app),
                    "hide" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.hide();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    // Only a left click, and only when the button comes back up. A Click
                    // event fires for every button, on press and on release; reacting
                    // to the right button stole focus from the menu Windows was opening,
                    // so the menu flashed shut or the window popped up instead.
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            // ── Intercept window close → hide to tray ────────────────────
            let window = app.get_webview_window("main").unwrap();
            let window_clone = window.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if CLOSE_TO_TRAY.load(Ordering::Relaxed) {
                        api.prevent_close();
                        let _ = window_clone.hide();
                    } else {
                        // Closing the main window quits the whole app, including any
                        // open media viewer windows (otherwise those keep it running).
                        window_clone.app_handle().exit(0);
                    }
                }
            });

            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            set_close_to_tray,

            terminal::spawn_terminal,
            terminal::prepare_script,
            terminal::write_to_terminal,
            terminal::close_terminal,
            logs::log_open_file,
            logs::log_open_text,
            logs::log_open_docker,
            logs::log_lines,
            logs::log_lines_at,
            logs::log_find,
            logs::log_refresh,
            logs::log_close,
            logs::log_find_path,
            folder_watch::watch_folder,
            team_server::team_server_check,
            team_server::team_server_setup,
            team_server::team_server_sign_in,
            team_server::team_server_check_invite,
            team_server::team_server_join_new,
            team_server::team_server_sign_out,
            team_server::team_server_status,
            team_sync::team_sync_set_server,
            team_sync::team_sync_now,
            team_sync::team_sync_set_vault,
            team_sync::team_sync_open_notes,
            team_sync::team_vault_folders,
            team_sync::team_sync_status,
            team_history::team_item_history,
            team_history::team_put_back,
            team_share::team_shared_projects,
            team_share::team_share_project,
            team_share::team_stop_sharing,
            team_share::team_leave_project,
            team_share::team_export_project,
            team_share::team_import_project,
            team_share::team_create_invite,
            team_share::team_invites,
            team_share::team_cancel_invite,
            team_share::team_resend_invite,
            team_share::team_test_email,
            team_share::team_join_project,
            team_share::team_members,
            team_share::team_set_role,
            team_share::team_remove_member,
            sql_client::sql_test_connection,
            sql_client::sql_connect,
            sql_client::sql_disconnect,
            sql_client::sql_save_password,
            sql_client::sql_forget_password,
            sql_client::sql_list_databases,
            sql_client::sql_list_tables,
            sql_client::sql_table_columns,
            sql_client::sql_fetch_rows,
            sql_client::sql_count_rows,
            sql_client::sql_apply_changes,
            sql_client::sql_run_query,
            sql_client::sql_cancel_query,
            terminal::resize_terminal,

            git::git_status,
            git::git_diff,
            git::git_decorations,
            git::git_mark_seen,
            git_history::git_history,
            git_history::git_commit_details,
            git_history::git_commit_diff,
            git_history::git_branches,
            git_history::git_switch,
            git_history::git_bring_back,

            sysmon::sysmon_subscribe,
            sysmon::sysmon_unsubscribe,
            sysmon::sysmon_kill,
            ports::ports_list,
            ports::ports_kill,
            storage::storage_scan,
            storage::storage_cancel,
            search::rank_file_names,
            projects::find_projects,
            projects::project_files,
            search::file_search_start,
            search::file_search_cancel,
            eyedropper::eyedropper_pick,

            api_request::send_api_request,
            docker::docker_overview,
            docker::docker_kept_data,
            docker::docker_free_port,
            docker::docker_start_desktop,
            docker::docker_stop_desktop,
            docker::docker_container,
            docker::docker_delete,
            docker::docker_logs,
            docker::docker_create_database,
            docker::docker_cancel_create,
            files::read_directory,
            files::open_with_default_app,
            open_with::find_editor_apps,
            open_with::open_with_app,
            open_with::app_icon,
            open_with::find_file_apps,
            open_with::open_with_file_app,
            files::delete_item,
            files::rename_item,
            files::create_directory,
            files::create_file,
            files::move_item,
            files::copy_item,
            files::read_file,
            files::is_text_file,
            files::write_file,
            files::read_file_base64,
            files::extract_video_thumbnail,
            files::generate_video_preview,
            files::get_directory_size,
            files::get_directory_sizes,
            files::get_available_drives,
            files::get_places,
            files::save_screenshot,
            files::get_playable_video,
            files::convert_audio,
            audio_edit::audio_analyze,
            audio_edit::audio_export,
            audio_edit::audio_export_cancel,
            video_edit::video_probe,
            video_edit::video_audio_track,
            video_edit::video_thumbnails,
            video_edit::video_export,
            video_edit::video_export_cancel,
            files::get_file_info,

            recycle_bin::recycle_bin_list,
            recycle_bin::recycle_bin_restore,
            recycle_bin::recycle_bin_delete,

            ffmpeg::ffmpeg_status,
            ffmpeg::ffmpeg_install,
            ffmpeg::ffmpeg_cancel_install,

            file_settings::get_thumbnail_cache_size,
            file_settings::clear_thumbnail_cache,
            file_settings::get_folder_size,
            file_settings::count_files_in_directory,
            file_settings::enforce_cache_limit,

            fonts::get_system_fonts,

            planner_commands::get_events,
            planner_commands::create_event,
            planner_commands::update_event,
            planner_commands::delete_event,
            planner_commands::get_recurring_event_instances,

            planner_commands::get_tasks,
            planner_commands::create_task,
            planner_commands::update_task,
            planner_commands::delete_task,
            planner_commands::reorder_tasks,
            planner_commands::toggle_task,

            planner_commands::get_task_lists,
            planner_commands::create_task_list,
            planner_commands::update_task_list,
            planner_commands::delete_task_list,

            planner_commands::get_time_blocks,
            planner_commands::create_time_block,
            planner_commands::update_time_block,
            planner_commands::delete_time_block,

            gantt_commands::get_gantt_projects,
            gantt_commands::get_gantt_calendar_items,
            gantt_commands::get_gantt_project,
            gantt_commands::create_gantt_project,
            gantt_commands::update_gantt_project,
            gantt_commands::delete_gantt_project,

            gantt_commands::get_gantt_tasks,
            gantt_commands::create_gantt_task,
            gantt_commands::update_gantt_task,
            gantt_commands::delete_gantt_task,
            gantt_commands::reorder_gantt_tasks,
            gantt_commands::batch_update_gantt_tasks,

            gantt_commands::get_gantt_dependencies,
            gantt_commands::create_gantt_dependency,
            gantt_commands::delete_gantt_dependency,
            gantt_commands::validate_dependencies,

            gantt_commands::get_gantt_milestones,
            gantt_commands::create_gantt_milestone,
            gantt_commands::update_gantt_milestone,
            gantt_commands::delete_gantt_milestone,

            vault::vault_default_root,
            vault::vault_path_kinds,
            vault::vault_save_attachment,
            vault::vault_load,
            screenshot::vault_screenshot,
            vault::vault_write_note,
            vault::vault_create_note,
            vault::vault_create_node,
            vault::vault_move,
            vault::vault_trash,
            project_db::projects_list,
            local_data::data_list,
            local_data::data_write,
            local_data::saved_command_check,
            local_data::saved_command_approve,
            local_data::data_import_once,
            data_backup::data_backup_name,
            data_backup::data_backup_save,
            data_backup::data_backup_inspect,
            data_backup::data_backup_auto,
            data_backup::data_backup_auto_status,
            data_backup::data_backup_open_folder,
            data_backup::data_backup_restore,
            project_db::project_create,
            project_db::project_rename,
            project_db::project_delete,
            project_db::project_link,
            project_db::project_unlink,
            project_db::project_set_main,
            project_db::project_retarget,
            project_db::project_forget,
            project_db::project_set_local_path,
            time_tracker::time_entries,
            time_tracker::time_running,
            time_tracker::time_project_names,
            time_tracker::time_start,
            time_tracker::time_stop,
            time_tracker::time_update,
            time_tracker::time_delete,
            time_tracker::time_restore,
            time_tracker::time_drop_idle,
            time_tracker::time_idle_ms,
            time_tracker::time_export_xlsx,
            sticky_commands::get_sticky_notes,
            sticky_commands::create_sticky_note,
            sticky_commands::update_sticky_note,
            sticky_commands::delete_sticky_note,
            sticky_commands::pop_out_sticky_note,
            sticky_commands::take_out_of_floating_stack,
            sticky_commands::add_to_floating_stack,
            sticky_commands::stack_notes_again,
            sticky_commands::start_sticky_note_drag,
            sticky_commands::return_sticky_note,
            sticky_commands::show_floating_sticky_notes,
            sticky_commands::focus_sticky_note,
            sticky_commands::restore_floating_sticky_notes,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
