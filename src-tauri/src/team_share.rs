//! Sharing projects on the team server: sharing one, inviting people, who's in
//! it with which role, joining with an invite code, leaving, and stopping
//! sharing. The server checks every role; the page hiding buttons is only a
//! convenience. Which rows sync with a shared project is sync_store's business,
//! and team_sync does the syncing. See docs/team-server-plan.md, Phase 2.

use reqwest::{Method, Url};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use toolkit_sync::api::{
    ChangeRoleRequest, CreateInviteRequest, CreateProjectRequest, InviteCodeRequest, InviteCreated, InviteInfo, MemberInfo,
    ProjectInfo,
};
use toolkit_sync::Role;

use crate::gantt_db::GanttDb;
use crate::local_data::LocalData;
use crate::project_db::ProjectDb;
use crate::sync_store::{self, GANTT_TABLES, PROJECT_TABLES, TOOLKIT_TABLES};
use crate::team_server;
use crate::team_sync::TeamSync;

/// The server's address for an API path, with each part of it encoded, as a
/// project's ID comes from whoever made the project.
fn address(url: &str, parts: &[&str]) -> Result<Url, String> {
    let mut address = Url::parse(url).map_err(|e| e.to_string())?;
    address.path_segments_mut().map_err(|_| format!("{url} can't have a path"))?.extend(parts);
    Ok(address)
}

/// Sends a signed-in request and reads its answer.
async fn call<T: DeserializeOwned>(sync: &TeamSync, method: Method, parts: &[&str], body: Option<&impl Serialize>) -> Result<T, String> {
    let (url, saved) = sync.signed_in()?;
    let mut request = team_server::client().request(method, address(&url, parts)?).bearer_auth(&saved.token);
    if let Some(body) = body {
        request = request.json(body);
    }
    team_server::send(request).await.map_err(|e| e.explain(&url))
}

/// Sends a signed-in request that answers with nothing.
async fn call_empty(sync: &TeamSync, method: Method, parts: &[&str], body: Option<&impl Serialize>) -> Result<(), String> {
    let (url, saved) = sync.signed_in()?;
    let mut request = team_server::client().request(method, address(&url, parts)?).bearer_auth(&saved.token);
    if let Some(body) = body {
        request = request.json(body);
    }
    team_server::send_empty(request).await.map_err(|e| e.explain(&url))
}

const NO_BODY: Option<&()> = None;

/// Tells the page that projects.db and gantt.db changed here.
fn changed(app: &AppHandle) {
    let _ = app.emit("projects-changed", ());
    let _ = app.emit("gantt-changed", ());
    let _ = app.emit("saved-data-changed", ["command"]);
}

// ---------- Sharing ----------

/// The shared projects the signed-in account is in, with its role in each.
#[tauri::command]
pub async fn team_shared_projects(sync: State<'_, TeamSync>) -> Result<Vec<ProjectInfo>, String> {
    call(&sync, Method::GET, &["api", "projects"], NO_BODY).await
}

/// Shares a project: puts it on the team server with this account as its
/// owner, and moves it, its links and its linked Gantt charts out of the
/// personal space to sync with it there instead.
#[tauri::command]
pub async fn team_share_project(app: AppHandle, sync: State<'_, TeamSync>, project_id: String) -> Result<ProjectInfo, String> {
    let name: String = {
        let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
        conn.query_row("SELECT name FROM projects WHERE id = ?1", [&project_id], |r| r.get(0)).map_err(|e| e.to_string())?
    };
    let _turn = sync.hold().await;
    let body = CreateProjectRequest { id: project_id.clone(), name };
    let info: ProjectInfo = call(&sync, Method::POST, &["api", "projects"], Some(&body)).await?;
    {
        let projects = app.state::<ProjectDb>().inner().0.lock().unwrap();
        let gantt = app.state::<GanttDb>().inner().0.lock().unwrap();
        let toolkit = app.state::<LocalData>().inner().0.lock().unwrap();
        sync_store::share_project(&projects, &gantt, &toolkit, &project_id).map_err(|e| e.to_string())?;
    }
    sync.wake();
    Ok(info)
}

/// Stops sharing a project, for its owner: it's deleted from the server and
/// goes from everyone else's computers at their next sync. Here it stays,
/// with what the others added, and syncs with the personal space again.
#[tauri::command]
pub async fn team_stop_sharing(app: AppHandle, sync: State<'_, TeamSync>, project_id: String) -> Result<(), String> {
    // Held from the deletion until the rows have moved back, or a round in
    // between would find the project gone and remove it here.
    let _turn = sync.hold().await;
    call_empty(&sync, Method::DELETE, &["api", "projects", &project_id], NO_BODY).await?;
    {
        let projects = app.state::<ProjectDb>().inner().0.lock().unwrap();
        let gantt = app.state::<GanttDb>().inner().0.lock().unwrap();
        let toolkit = app.state::<LocalData>().inner().0.lock().unwrap();
        sync_store::unshare(&projects, &gantt, &toolkit, &project_id).map_err(|e| e.to_string())?;
    }
    sync.wake();
    Ok(())
}

/// Leaves a shared project. It and its Gantt charts go from this computer
/// straight away; nothing is deleted for anyone else.
#[tauri::command]
pub async fn team_leave_project(app: AppHandle, sync: State<'_, TeamSync>, project_id: String) -> Result<(), String> {
    let (_, saved) = sync.signed_in()?;
    let me = saved.user.id.to_string();
    let _turn = sync.hold().await;
    call_empty(&sync, Method::DELETE, &["api", "projects", &project_id, "members", &me], NO_BODY).await?;
    {
        let projects = app.state::<ProjectDb>().inner().0.lock().unwrap();
        sync_store::drop_space(&projects, PROJECT_TABLES, &project_id).map_err(|e| e.to_string())?;
        let gantt = app.state::<GanttDb>().inner().0.lock().unwrap();
        sync_store::drop_space(&gantt, GANTT_TABLES, &project_id).map_err(|e| e.to_string())?;
        let toolkit = app.state::<LocalData>().inner().0.lock().unwrap();
        sync_store::drop_space(&toolkit, TOOLKIT_TABLES, &project_id).map_err(|e| e.to_string())?;
    }
    changed(&app);
    sync.wake();
    Ok(())
}

// ---------- Invites ----------

/// A new invite code, for owners. It works once, within 7 days, and is shown
/// only now: the server keeps a hash of it.
#[tauri::command]
pub async fn team_create_invite(sync: State<'_, TeamSync>, project_id: String, role: Role) -> Result<InviteCreated, String> {
    let body = CreateInviteRequest { role };
    call(&sync, Method::POST, &["api", "projects", &project_id, "invites"], Some(&body)).await
}

/// A project's invite codes that can still be used, for owners.
#[tauri::command]
pub async fn team_invites(sync: State<'_, TeamSync>, project_id: String) -> Result<Vec<InviteInfo>, String> {
    call(&sync, Method::GET, &["api", "projects", &project_id, "invites"], NO_BODY).await
}

#[tauri::command]
pub async fn team_cancel_invite(sync: State<'_, TeamSync>, project_id: String, invite_id: String) -> Result<(), String> {
    call_empty(&sync, Method::DELETE, &["api", "projects", &project_id, "invites", &invite_id], NO_BODY).await
}

/// Joins a shared project with an invite code, for someone signed in. The
/// project comes down with the sync that starts now.
#[tauri::command]
pub async fn team_join_project(sync: State<'_, TeamSync>, code: String) -> Result<ProjectInfo, String> {
    let body = InviteCodeRequest { code };
    let info = call(&sync, Method::POST, &["api", "invites", "accept"], Some(&body)).await?;
    sync.wake();
    Ok(info)
}

// ---------- Members ----------

/// Who's in a shared project, owners first.
#[tauri::command]
pub async fn team_members(sync: State<'_, TeamSync>, project_id: String) -> Result<Vec<MemberInfo>, String> {
    call(&sync, Method::GET, &["api", "projects", &project_id, "members"], NO_BODY).await
}

/// Gives a member another role, for owners.
#[tauri::command]
pub async fn team_set_role(sync: State<'_, TeamSync>, project_id: String, user_id: String, role: Role) -> Result<(), String> {
    let body = ChangeRoleRequest { role };
    call_empty(&sync, Method::PUT, &["api", "projects", &project_id, "members", &user_id], Some(&body)).await
}

/// Takes someone out of a shared project, for owners. It goes from their
/// computers at their next sync.
#[tauri::command]
pub async fn team_remove_member(sync: State<'_, TeamSync>, project_id: String, user_id: String) -> Result<(), String> {
    call_empty(&sync, Method::DELETE, &["api", "projects", &project_id, "members", &user_id], NO_BODY).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_encode_each_part() {
        let url = address("http://my-pc:8787", &["api", "projects", "a b/c?", "members"]).unwrap();
        assert_eq!(url.as_str(), "http://my-pc:8787/api/projects/a%20b%2Fc%3F/members");
    }
}
