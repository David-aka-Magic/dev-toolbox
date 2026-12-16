//! Signing in to a team server (`toolkit-server`). See docs/team-server-plan.md.
//!
//! The sign-in token is kept in Windows Credential Manager, under the server's
//! address, and never leaves this file: the web page asks for the state of a
//! server and gets back who is signed in, not the token.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use toolkit_sync::api::{
    ErrorResponse, HealthResponse, InviteCodeRequest, InvitePreview, InviteSignupRequest, InviteSignupResponse, LoginRequest,
    SessionResponse, SetupRequest, UserInfo,
};
use toolkit_sync::API_VERSION;

const KEYRING_SERVICE: &str = "dev-toolkit-team-server";
/// The port toolkit-server listens on unless it's told otherwise.
pub const DEFAULT_PORT: u16 = 8787;

/// What Credential Manager holds for each server.
#[derive(Serialize, Deserialize)]
pub(crate) struct Saved {
    pub(crate) token: String,
    pub(crate) user: UserInfo,
}

/// A server that answered `/health`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    /// The address as it's saved: `http://host:port`.
    pub url: String,
    pub version: String,
    /// True until its first account, the admin, has been made.
    pub needs_setup: bool,
    /// Whether it has mail settings, so invites can be sent by email.
    pub can_email: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionState {
    /// No sign-in saved for this server.
    SignedOut,
    /// Signed in, and the server answered.
    Connected,
    /// Signed in, but the server can't be reached right now. Everything keeps working.
    Offline,
    /// The server answered, but not in a way the app understands.
    Problem,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub url: String,
    pub state: ConnectionState,
    /// Who is signed in, also while offline.
    pub user: Option<UserInfo>,
    /// Something to show the person, such as why they were signed out.
    pub message: Option<String>,
}

// ---------- Commands ----------

/// Checks that a server is there and is one this app can talk to.
#[tauri::command]
pub async fn team_server_check(url: String) -> Result<ServerInfo, String> {
    let url = normalize_url(&url)?;
    let health = fetch_health(&url).await?;
    Ok(ServerInfo { url, version: health.version, needs_setup: health.needs_setup, can_email: health.can_email })
}

/// Makes the server's first account, the admin, and signs in with it.
#[tauri::command]
pub async fn team_server_setup(url: String, setup_code: String, username: String, password: String) -> Result<Status, String> {
    let url = normalize_url(&url)?;
    fetch_health(&url).await?;
    let body = SetupRequest { setup_code, username, password, device_name: device_name() };
    let session: SessionResponse = send(client().post(format!("{url}/api/setup")).json(&body))
        .await
        .map_err(|e| e.explain(&url))?;
    save_session(&url, session)
}

#[tauri::command]
pub async fn team_server_sign_in(url: String, username: String, password: String) -> Result<Status, String> {
    let url = normalize_url(&url)?;
    fetch_health(&url).await?;
    let body = LoginRequest { username, password, device_name: device_name() };
    let session: SessionResponse = send(client().post(format!("{url}/api/auth/login")).json(&body))
        .await
        .map_err(|e| e.explain(&url))?;
    // Signing in again replaces an older sign-in; end that one on the server too.
    if let Some(old) = load(&url) {
        let _ = send_empty(client().post(format!("{url}/api/auth/logout")).bearer_auth(old.token)).await;
    }
    save_session(&url, session)
}

/// What an invite code is for, such as "Launch, as an editor", without using it.
/// Works before signing in, so someone new can see what they're joining.
#[tauri::command]
pub async fn team_server_check_invite(url: String, code: String) -> Result<InvitePreview, String> {
    let url = normalize_url(&url)?;
    let body = InviteCodeRequest { code };
    send(client().post(format!("{url}/api/invites/check")).json(&body)).await.map_err(|e| e.explain(&url))
}

/// Makes an account with an invite code, joins its project and signs in. The
/// project comes down with the next sync.
#[tauri::command]
pub async fn team_server_join_new(url: String, code: String, username: String, password: String) -> Result<Status, String> {
    let url = normalize_url(&url)?;
    fetch_health(&url).await?;
    let body = InviteSignupRequest { code, username, password, device_name: device_name() };
    let joined: InviteSignupResponse = send(client().post(format!("{url}/api/invites/signup")).json(&body))
        .await
        .map_err(|e| e.explain(&url))?;
    if let Some(old) = load(&url) {
        let _ = send_empty(client().post(format!("{url}/api/auth/logout")).bearer_auth(old.token)).await;
    }
    save_session(&url, joined.session)
}

/// Forgets the sign-in on this computer, and ends it on the server if the server can be reached.
#[tauri::command]
pub async fn team_server_sign_out(url: String) -> Result<(), String> {
    let url = normalize_url(&url)?;
    if let Some(saved) = load(&url) {
        let _ = send_empty(client().post(format!("{url}/api/auth/logout")).bearer_auth(saved.token)).await;
    }
    forget(&url)
}

/// Whether this computer is signed in to a server, and whether the server can be reached.
#[tauri::command]
pub async fn team_server_status(url: String) -> Result<Status, String> {
    let url = normalize_url(&url)?;
    let Some(saved) = load(&url) else {
        return Ok(Status { url, state: ConnectionState::SignedOut, user: None, message: None });
    };
    let answer: Result<UserInfo, CallError> = send(client().get(format!("{url}/api/me")).bearer_auth(&saved.token)).await;
    Ok(match answer {
        Ok(user) => {
            // The admin may have changed the account; keep what's saved up to date.
            if user.username != saved.user.username || user.is_admin != saved.user.is_admin {
                store(&url, &Saved { token: saved.token, user: user.clone() })?;
            }
            Status { url, state: ConnectionState::Connected, user: Some(user), message: None }
        }
        Err(CallError::Offline(_)) => Status {
            url,
            state: ConnectionState::Offline,
            user: Some(saved.user),
            message: Some("The server can't be reached right now. Everything keeps working here.".into()),
        },
        Err(CallError::Rejected { status: StatusCode::UNAUTHORIZED, message }) => {
            forget(&url)?;
            Status { url, state: ConnectionState::SignedOut, user: None, message: Some(message) }
        }
        Err(e) => Status { url: url.clone(), state: ConnectionState::Problem, user: Some(saved.user), message: Some(e.explain(&url)) },
    })
}

// ---------- Addresses ----------

/// Turns what someone typed into the address the app saves: `http://host:port`.
/// With no `http://` or `https://`, it's `http://`, and with no port as well, it's
/// [`DEFAULT_PORT`]. Plain http is fine over Tailscale, which encrypts the traffic itself.
pub fn normalize_url(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("Type the server's address, such as my-pc or 100.101.102.103.".into());
    }
    let typed_scheme = raw.contains("://");
    let mut url = Url::parse(&if typed_scheme { raw.to_string() } else { format!("http://{raw}") })
        .map_err(|e| format!("\"{raw}\" isn't an address the app understands ({e})."))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("The address has to start with http:// or https://, or with neither.".into());
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(format!("\"{raw}\" has no computer name or IP address in it."));
    }
    if !typed_scheme && url.port().is_none() {
        let _ = url.set_port(Some(DEFAULT_PORT));
    }
    Ok(url.origin().ascii_serialization())
}

// ---------- Talking to the server ----------

pub(crate) fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
        .expect("building an HTTP client")
}

fn device_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty())
}

#[derive(Debug)]
pub(crate) enum CallError {
    /// Nothing answered.
    Offline(String),
    /// The server answered with an error, and said why.
    Rejected { status: StatusCode, message: String },
    /// Something answered, but not the way toolkit-server does.
    Unexpected(String),
    /// Something went wrong on this computer, such as in a database.
    Local(String),
}

impl From<rusqlite::Error> for CallError {
    fn from(e: rusqlite::Error) -> Self {
        CallError::Local(e.to_string())
    }
}

impl CallError {
    pub(crate) fn explain(self, url: &str) -> String {
        match self {
            CallError::Offline(detail) => format!(
                "Can't reach {url}. Check that the server is running and that this computer can reach it (on Tailscale, both have to be on the tailnet). ({detail})"
            ),
            CallError::Rejected { message, .. } => message,
            CallError::Unexpected(detail) => format!("{url} answered, but it doesn't look like a Dev Toolkit team server. ({detail})"),
            CallError::Local(detail) => detail,
        }
    }
}

pub(crate) async fn send<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, CallError> {
    let response = answer(request).await?;
    let bytes = response.bytes().await.map_err(|e| CallError::Offline(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| CallError::Unexpected(e.to_string()))
}

pub(crate) async fn send_empty(request: RequestBuilder) -> Result<(), CallError> {
    answer(request).await.map(|_| ())
}

/// Sends a request and turns an error answer into the server's own message.
async fn answer(request: RequestBuilder) -> Result<reqwest::Response, CallError> {
    let response = request.send().await.map_err(|e| CallError::Offline(cause(e)))?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let bytes = response.bytes().await.unwrap_or_default();
    match serde_json::from_slice::<ErrorResponse>(&bytes) {
        Ok(body) => Err(CallError::Rejected { status, message: body.error }),
        Err(_) => Err(CallError::Unexpected(format!("it answered {status}"))),
    }
}

/// The innermost reason a request failed, such as "connection refused".
/// `explain` already names the server, so the URL is left out.
fn cause(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(inner) = source {
        text = inner.to_string();
        source = inner.source();
    }
    text
}

async fn fetch_health(url: &str) -> Result<HealthResponse, String> {
    let health: HealthResponse = send(client().get(format!("{url}/health"))).await.map_err(|e| e.explain(url))?;
    if health.api_version != API_VERSION {
        let newer = if health.api_version > API_VERSION { "the server is newer than this app" } else { "this app is newer than the server" };
        return Err(format!(
            "This app and the server don't speak the same version ({newer}: API {} here, {} there). Update the older one.",
            API_VERSION, health.api_version
        ));
    }
    Ok(health)
}

// ---------- Credential Manager ----------

fn entry(url: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, url).map_err(|e| format!("Credential Manager: {e}"))
}

pub(crate) fn load(url: &str) -> Option<Saved> {
    let secret = entry(url).ok()?.get_password().ok()?;
    serde_json::from_str(&secret).ok()
}

fn store(url: &str, saved: &Saved) -> Result<(), String> {
    let json = serde_json::to_string(saved).map_err(|e| e.to_string())?;
    entry(url)?.set_password(&json).map_err(|e| format!("Couldn't save the sign-in in Credential Manager: {e}"))
}

fn forget(url: &str) -> Result<(), String> {
    match entry(url)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Couldn't remove the sign-in from Credential Manager: {e}")),
    }
}

fn save_session(url: &str, session: SessionResponse) -> Result<Status, String> {
    store(url, &Saved { token: session.token, user: session.user.clone() })?;
    Ok(Status { url: url.to_string(), state: ConnectionState::Connected, user: Some(session.user), message: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_http_and_the_default_port() {
        assert_eq!(normalize_url("my-pc").unwrap(), "http://my-pc:8787");
        assert_eq!(normalize_url(" My-PC/ ").unwrap(), "http://my-pc:8787");
        assert_eq!(normalize_url("100.101.102.103").unwrap(), "http://100.101.102.103:8787");
        assert_eq!(normalize_url("localhost:9000").unwrap(), "http://localhost:9000");
    }

    #[test]
    fn a_typed_scheme_is_kept_as_it_is() {
        assert_eq!(normalize_url("http://my-pc:8787/").unwrap(), "http://my-pc:8787");
        assert_eq!(normalize_url("https://toolkit.example.com").unwrap(), "https://toolkit.example.com");
        assert_eq!(normalize_url("https://toolkit.example.com/some/path").unwrap(), "https://toolkit.example.com");
    }

    #[test]
    fn bad_addresses_are_refused() {
        assert!(normalize_url("").is_err());
        assert!(normalize_url("   ").is_err());
        assert!(normalize_url("ftp://my-pc").is_err());
        assert!(normalize_url("http://").is_err());
        assert!(normalize_url("my pc").is_err());
    }
}
