//! Sending email: invites, and the admin's test that the settings work.
//!
//! The server sends through a mail account the host already has, such as a
//! Gmail address with an app password, or a service like Resend or Mailgun. It
//! runs no mail server of its own. Settings come from environment variables;
//! without `SMTP_HOST` the server sends nothing and invites are codes only:
//! - `SMTP_HOST`: the mail server, such as `smtp.gmail.com`.
//! - `SMTP_SECURITY`: `starttls` (the default), `tls`, or `none` (only for a
//!   mail server on the same computer or network).
//! - `SMTP_PORT`: defaults to 587 for starttls, 465 for tls and 25 for none.
//! - `SMTP_USERNAME`, `SMTP_PASSWORD`: the account's sign-in, if it needs one.
//! - `SMTP_FROM`: who the email is from, such as `Dev Toolkit <me@gmail.com>`.
//! - `PUBLIC_URL`: the server's address for emails to give, such as
//!   `http://my-server.example:8787`. Without it, the inviter's app says the
//!   address it reaches the server at.

use std::time::Duration;

use chrono::{DateTime, Utc};
use lettre::message::header::ContentType;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use sqlx::PgConnection;
use toolkit_sync::api::{InviteCreated, MAX_EMAILS_PER_HOUR};
use toolkit_sync::Role;
use uuid::Uuid;

use crate::accounts::get_user;
use crate::error::AppError;
use crate::sharing;
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Security {
    StartTls,
    Tls,
    None,
}

/// The mail settings, as read from the environment.
#[derive(Debug, Clone, PartialEq)]
pub struct MailSettings {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub login: Option<(String, String)>,
    pub from: Mailbox,
    pub public_url: Option<String>,
}

impl MailSettings {
    /// The settings from `var`, which looks up an environment variable. None
    /// without `SMTP_HOST`; an error that says what's wrong when they don't add up.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let var = |name: &str| var(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let Some(host) = var("SMTP_HOST") else { return Ok(None) };
        let security = match var("SMTP_SECURITY").map(|s| s.to_ascii_lowercase()).as_deref() {
            None | Some("starttls") => Security::StartTls,
            Some("tls") => Security::Tls,
            Some("none") => Security::None,
            Some(other) => return Err(format!("SMTP_SECURITY is \"{other}\": it can be starttls, tls or none.")),
        };
        let port = match var("SMTP_PORT") {
            Some(port) => port.parse().map_err(|_| format!("SMTP_PORT is \"{port}\", which isn't a port number."))?,
            None => match security {
                Security::StartTls => 587,
                Security::Tls => 465,
                Security::None => 25,
            },
        };
        let login = match (var("SMTP_USERNAME"), var("SMTP_PASSWORD")) {
            (Some(user), Some(password)) => Some((user, password)),
            (None, None) => None,
            _ => return Err("SMTP_USERNAME and SMTP_PASSWORD go together: set both, or neither.".into()),
        };
        let from = var("SMTP_FROM")
            .or_else(|| login.as_ref().map(|(user, _)| user.clone()).filter(|u| u.contains('@')))
            .ok_or("SMTP_FROM isn't set. It's who emails are from, such as \"Dev Toolkit <me@gmail.com>\".")?;
        let from: Mailbox = from.parse().map_err(|e| format!("SMTP_FROM isn't an email address ({e})."))?;
        let public_url = var("PUBLIC_URL").map(|url| url.trim_end_matches('/').to_string());
        if let Some(url) = &public_url {
            server_address(url).map_err(|_| format!("PUBLIC_URL is \"{url}\": it should look like http://my-server.example:8787."))?;
        }
        Ok(Some(MailSettings { host, port, security, login, from, public_url }))
    }
}

/// Sends email with the host's mail settings.
pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    public_url: Option<String>,
}

impl Mailer {
    pub fn new(settings: MailSettings) -> Result<Self, String> {
        let builder = match settings.security {
            Security::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&settings.host),
            Security::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&settings.host),
            Security::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&settings.host)),
        }
        .map_err(|e| format!("SMTP_HOST \"{}\": {e}", settings.host))?;
        let mut builder = builder.port(settings.port).timeout(Some(Duration::from_secs(20)));
        if let Some((user, password)) = settings.login {
            builder = builder.credentials(Credentials::new(user, password));
        }
        Ok(Mailer { transport: builder.build(), from: settings.from, public_url: settings.public_url })
    }

    /// Reads the settings from the environment. None when there are none.
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(settings) = MailSettings::from_vars(|name| std::env::var(name).ok())? else { return Ok(None) };
        let (host, port, from) = (settings.host.clone(), settings.port, settings.from.to_string());
        let mailer = Mailer::new(settings)?;
        tracing::info!("Email: invites are sent through {host}:{port}, from {from}.");
        Ok(Some(mailer))
    }

    async fn send(&self, to: &Address, subject: &str, body: String) -> Result<(), AppError> {
        let message = Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(None, to.clone()))
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .map_err(|e| AppError::Internal(format!("building an email: {e}")))?;
        self.transport.send(message).await.map_err(|e| {
            tracing::warn!("Couldn't send an email to {to}: {e}");
            AppError::MailFailed(format!("The email couldn't be sent: {e}. Check the server's mail settings."))
        })?;
        Ok(())
    }

    /// The server's address for an email: `PUBLIC_URL`, or else the one the app gave.
    fn address(&self, from_app: Option<&str>) -> Result<String, AppError> {
        match (&self.public_url, from_app) {
            (Some(url), _) => Ok(url.clone()),
            (None, Some(url)) => server_address(url),
            (None, None) => Err(AppError::bad_request("Say the server's address for the email to give.")),
        }
    }
}

/// An http or https address, without a slash at the end.
fn server_address(url: &str) -> Result<String, AppError> {
    let url = url.trim().trim_end_matches('/');
    let ok = (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() <= 200
        && url.len() > "https://".len()
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok {
        Ok(url.to_string())
    } else {
        Err(AppError::bad_request("The server's address should look like http://my-server.example:8787."))
    }
}

fn email_address(email: &str) -> Result<Address, AppError> {
    email.trim().parse().map_err(|_| AppError::bad_request(format!("\"{}\" isn't an email address.", email.trim())))
}

fn mailer(state: &AppState) -> Result<&Mailer, AppError> {
    state.mailer.as_deref().ok_or_else(|| {
        AppError::bad_request(
            "This server has no mail settings, so it can't send email. Send the invite code yourself, \
             or ask whoever runs the server to add them (see \"Email invites\" in the README).",
        )
    })
}

/// Refuses once `user` has sent [`MAX_EMAILS_PER_HOUR`] in the last hour, and
/// otherwise counts one more. Counted in the caller's transaction, so an email
/// that doesn't go doesn't count.
async fn count_email(db: &mut PgConnection, user: Uuid) -> Result<(), AppError> {
    let sent: i64 = sqlx::query_scalar("SELECT count(*) FROM sent_emails WHERE sent_by = $1 AND sent_at > now() - interval '1 hour'")
        .bind(user)
        .fetch_one(&mut *db)
        .await?;
    if sent >= MAX_EMAILS_PER_HOUR {
        return Err(AppError::TooManyRequests(format!(
            "You've sent {MAX_EMAILS_PER_HOUR} emails in the last hour, which is as many as the server sends for one account. Try again later."
        )));
    }
    sqlx::query("INSERT INTO sent_emails (sent_by) VALUES ($1)").bind(user).execute(&mut *db).await?;
    Ok(())
}

/// The subject and text of an invite email.
pub fn invite_text(inviter: &str, project: &str, role: Role, server: &str, code: &str, expires: DateTime<Utc>) -> (String, String) {
    let subject = format!("{inviter} invited you to {project} on Dev Toolkit");
    let role = if role == Role::Viewer { "a viewer" } else { "an editor" };
    let until = expires.format("%B %-d, %Y");
    let body = format!(
        "Hi,\n\n\
         {inviter} invited you to the project \"{project}\" on a Dev Toolkit team server, as {role}.\n\n\
         To join:\n\
         1. Open Dev Toolkit and go to Settings, then Team Server.\n\
         2. Enter the server address: {server}\n\
         3. Under \"Join a shared project\", enter this invite code: {code}\n   \
            No account on this server yet? Choose \"I have an invite code and no account here\" instead of signing in, and make one with the same code.\n\n\
         The code works once, until {until}.\n\n\
         If you weren't expecting this, you can ignore this email.\n"
    );
    (subject, body)
}

/// The inviter's username and the project's name, for an invite email.
async fn names(db: &mut PgConnection, user: Uuid, project_id: &str) -> Result<(String, String), AppError> {
    let inviter = get_user(&mut *db, user).await?.username;
    let project: String = sqlx::query_scalar("SELECT name FROM projects WHERE id = $1").bind(project_id).fetch_one(&mut *db).await?;
    Ok((inviter, project))
}

/// Emails an invite that `create` or `renew` just made in `tx`, and keeps it
/// only if the email went.
async fn send_invite(
    state: &AppState,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    user: Uuid,
    project_id: &str,
    mut made: InviteCreated,
    to: &Address,
    server: &str,
) -> Result<InviteCreated, AppError> {
    count_email(&mut tx, user).await?;
    let (inviter, project) = names(&mut tx, user, project_id).await?;
    let (subject, body) = invite_text(&inviter, &project, made.invite.role, server, &made.code, made.invite.expires_at);
    mailer(state)?.send(to, &subject, body).await?;
    let at: DateTime<Utc> = sqlx::query_scalar("UPDATE invites SET emailed_at = now() WHERE id = $1 RETURNING emailed_at")
        .bind(made.invite.id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    made.invite.emailed_at = Some(at);
    tracing::info!("Invite {} to project {project_id} was emailed.", made.invite.id);
    Ok(made)
}

/// Makes an invite and emails its code to `email`. The code comes back too, for
/// the owner to pass on another way if the email doesn't arrive.
pub async fn invite_by_email(
    state: &AppState,
    user: Uuid,
    project_id: &str,
    role: Role,
    email: &str,
    server_url: Option<&str>,
) -> Result<InviteCreated, AppError> {
    let to = email_address(email)?;
    let server = mailer(state)?.address(server_url)?;
    let mut tx = state.db.begin().await?;
    let made = sharing::create_invite_in(&mut tx, user, project_id, role, Some(to.as_ref())).await?;
    send_invite(state, tx, user, project_id, made, &to, &server).await
}

/// Emails an invite again with a new code, which works for another week.
pub async fn resend_invite(
    state: &AppState,
    user: Uuid,
    project_id: &str,
    invite_id: Uuid,
    server_url: Option<&str>,
) -> Result<InviteCreated, AppError> {
    let server = mailer(state)?.address(server_url)?;
    let mut tx = state.db.begin().await?;
    let made = sharing::renew_invite(&mut tx, user, project_id, invite_id).await?;
    let to = email_address(made.invite.email.as_deref().unwrap_or_default())?;
    send_invite(state, tx, user, project_id, made, &to, &server).await
}

/// Sends a test email, for the server's admin to see the settings work.
pub async fn test_email(state: &AppState, user: Uuid, to: &str, server_url: Option<&str>) -> Result<(), AppError> {
    let mailer = mailer(state)?;
    let mut tx = state.db.begin().await?;
    if !get_user(&mut *tx, user).await?.is_admin {
        return Err(AppError::Forbidden("Only the server's admin can send a test email.".into()));
    }
    let to = email_address(to)?;
    let at = mailer.address(server_url).map(|url| format!(" at {url}")).unwrap_or_default();
    count_email(&mut tx, user).await?;
    let body = format!("This is a test from your Dev Toolkit team server{at}.\n\nIts mail settings work, so invites can be sent by email.\n");
    mailer.send(&to, "Dev Toolkit team server: test email", body).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use crate::testing::{database, new_user};

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn settings_come_from_the_environment() {
        assert_eq!(MailSettings::from_vars(vars(&[])).unwrap(), None);
        let s = MailSettings::from_vars(vars(&[
            ("SMTP_HOST", "smtp.gmail.com"),
            ("SMTP_USERNAME", "me@gmail.com"),
            ("SMTP_PASSWORD", "abcd efgh"),
            ("PUBLIC_URL", "http://home.example:8787/"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!((s.port, s.security), (587, Security::StartTls));
        assert_eq!(s.from.email.to_string(), "me@gmail.com");
        assert_eq!(s.public_url.as_deref(), Some("http://home.example:8787"));
        let tls = MailSettings::from_vars(vars(&[("SMTP_HOST", "h"), ("SMTP_SECURITY", "TLS"), ("SMTP_FROM", "A <a@b.c>")])).unwrap().unwrap();
        assert_eq!(tls.port, 465);
    }

    #[test]
    fn settings_that_dont_add_up_say_why() {
        let err = |pairs: &[(&str, &str)]| MailSettings::from_vars(vars(pairs)).unwrap_err();
        assert!(err(&[("SMTP_HOST", "h")]).contains("SMTP_FROM"));
        assert!(err(&[("SMTP_HOST", "h"), ("SMTP_FROM", "a@b.c"), ("SMTP_SECURITY", "ssl")]).contains("SMTP_SECURITY"));
        assert!(err(&[("SMTP_HOST", "h"), ("SMTP_FROM", "a@b.c"), ("SMTP_USERNAME", "u")]).contains("together"));
        assert!(err(&[("SMTP_HOST", "h"), ("SMTP_FROM", "a@b.c"), ("SMTP_PORT", "lots")]).contains("SMTP_PORT"));
        assert!(err(&[("SMTP_HOST", "h"), ("SMTP_FROM", "a@b.c"), ("PUBLIC_URL", "home:8787")]).contains("PUBLIC_URL"));
    }

    #[test]
    fn an_invite_email_says_how_to_join() {
        let expires = "2026-12-23T10:00:00Z".parse().unwrap();
        let (subject, body) = invite_text("dana", "Launch", Role::Viewer, "http://home:8787", "K7QF-M2XP-9RTD", expires);
        assert_eq!(subject, "dana invited you to Launch on Dev Toolkit");
        assert!(body.contains("as a viewer"));
        assert!(body.contains("http://home:8787"));
        assert!(body.contains("K7QF-M2XP-9RTD"));
        assert!(body.contains("December 23, 2026"));
    }

    /// A mail server that takes every email and keeps its text, or with
    /// `refuse`, turns every recipient away.
    async fn fake_mail_server(refuse: bool) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = Arc::new(Mutex::new(Vec::new()));
        let kept = got.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let kept = kept.clone();
                tokio::spawn(async move {
                    let (read, mut write) = socket.into_split();
                    let mut lines = BufReader::new(read).lines();
                    write.write_all(b"220 fake ready\r\n").await.unwrap();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let command = line.to_ascii_uppercase();
                        let answer: &[u8] = if command.starts_with("EHLO") || command.starts_with("HELO") {
                            b"250 fake\r\n"
                        } else if command.starts_with("RCPT") && refuse {
                            b"550 no such person\r\n"
                        } else if command.starts_with("DATA") {
                            write.write_all(b"354 go on\r\n").await.unwrap();
                            let mut text = String::new();
                            while let Ok(Some(line)) = lines.next_line().await {
                                if line == "." {
                                    break;
                                }
                                text.push_str(&line);
                                text.push('\n');
                            }
                            kept.lock().unwrap().push(text);
                            b"250 kept\r\n"
                        } else if command.starts_with("QUIT") {
                            let _ = write.write_all(b"221 bye\r\n").await;
                            break;
                        } else {
                            b"250 ok\r\n"
                        };
                        write.write_all(answer).await.unwrap();
                    }
                });
            }
        });
        (port, got)
    }

    async fn state_with_mail(db: sqlx::PgPool, refuse: bool) -> (AppState, Arc<Mutex<Vec<String>>>) {
        let (port, got) = fake_mail_server(refuse).await;
        let settings = MailSettings {
            host: "127.0.0.1".into(),
            port,
            security: Security::None,
            login: None,
            from: "Team <team@example.com>".parse().unwrap(),
            public_url: None,
        };
        (AppState::for_tests(db, Some(Mailer::new(settings).unwrap())), got)
    }

    async fn shared_project(state: &AppState) -> (toolkit_sync::api::UserInfo, String) {
        let owner = new_user(&state.db).await;
        let project = format!("p{}", Uuid::new_v4().simple());
        let req = toolkit_sync::api::CreateProjectRequest { id: project.clone(), name: "Launch".into() };
        sharing::create_project(&state.db, owner.id, req).await.unwrap();
        (owner, project)
    }

    /// The invite code in an email's text.
    fn code_in(text: &str) -> String {
        text.split("invite code: ").nth(1).unwrap().split_whitespace().next().unwrap().to_string()
    }

    #[tokio::test]
    async fn an_emailed_invite_sends_a_code_that_works() {
        let Some(db) = database().await else { return };
        let (state, got) = state_with_mail(db, false).await;
        let (owner, project) = shared_project(&state).await;
        let made = invite_by_email(&state, owner.id, &project, Role::Editor, "friend@example.com", Some("http://home:8787")).await.unwrap();
        assert_eq!(made.invite.email.as_deref(), Some("friend@example.com"));
        assert!(made.invite.emailed_at.is_some());
        let text = got.lock().unwrap().pop().unwrap();
        assert!(text.contains("To: friend@example.com"));
        assert!(text.contains("http://home:8787"));
        assert_eq!(code_in(&text), made.code);

        let friend = new_user(&state.db).await;
        sharing::accept_invite(&state.db, friend.id, &made.code).await.unwrap();
    }

    #[tokio::test]
    async fn sending_again_makes_a_new_code_and_the_old_stops_working() {
        let Some(db) = database().await else { return };
        let (state, got) = state_with_mail(db, false).await;
        let (owner, project) = shared_project(&state).await;
        let first = invite_by_email(&state, owner.id, &project, Role::Viewer, "friend@example.com", Some("http://home:8787")).await.unwrap();
        let again = resend_invite(&state, owner.id, &project, first.invite.id, Some("http://home:8787")).await.unwrap();
        assert_eq!(again.invite.id, first.invite.id);
        assert_ne!(again.code, first.code);
        assert_eq!(code_in(&got.lock().unwrap().pop().unwrap()), again.code);
        assert!(sharing::check_invite(&state.db, &first.code).await.is_err());
        assert!(sharing::check_invite(&state.db, &again.code).await.is_ok());

        // A code-only invite has nowhere to be sent.
        let plain = sharing::create_invite(&state.db, owner.id, &project, Role::Viewer).await.unwrap();
        assert!(matches!(resend_invite(&state, owner.id, &project, plain.invite.id, Some("http://home:8787")).await, Err(AppError::NotFound(_))));
        // Nor can someone who isn't an owner send one.
        let other = new_user(&state.db).await;
        assert!(matches!(resend_invite(&state, other.id, &project, first.invite.id, Some("http://home:8787")).await, Err(AppError::Forbidden(_))));
    }

    #[tokio::test]
    async fn an_email_that_doesnt_go_leaves_no_invite() {
        let Some(db) = database().await else { return };
        let (state, _) = state_with_mail(db, true).await;
        let (owner, project) = shared_project(&state).await;
        let sent = invite_by_email(&state, owner.id, &project, Role::Editor, "nobody@example.com", Some("http://home:8787")).await;
        assert!(matches!(sent, Err(AppError::MailFailed(_))), "{sent:?}");
        assert!(sharing::list_invites(&state.db, owner.id, &project).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn without_mail_settings_nothing_is_sent() {
        let Some(db) = database().await else { return };
        let state = AppState::for_tests(db, None);
        let (owner, project) = shared_project(&state).await;
        let sent = invite_by_email(&state, owner.id, &project, Role::Editor, "friend@example.com", Some("http://home:8787")).await;
        assert!(matches!(sent, Err(AppError::BadRequest(m)) if m.contains("no mail settings")));
    }

    #[tokio::test]
    async fn one_account_can_only_send_so_many_an_hour() {
        let Some(db) = database().await else { return };
        let (state, got) = state_with_mail(db, false).await;
        let (owner, project) = shared_project(&state).await;
        for _ in 0..MAX_EMAILS_PER_HOUR {
            sqlx::query("INSERT INTO sent_emails (sent_by) VALUES ($1)").bind(owner.id).execute(&state.db).await.unwrap();
        }
        let sent = invite_by_email(&state, owner.id, &project, Role::Editor, "friend@example.com", Some("http://home:8787")).await;
        assert!(matches!(sent, Err(AppError::TooManyRequests(_))), "{sent:?}");
        assert!(got.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn only_the_admin_sends_a_test_email() {
        let Some(db) = database().await else { return };
        let (state, got) = state_with_mail(db, false).await;
        let someone = new_user(&state.db).await;
        assert!(matches!(test_email(&state, someone.id, "me@example.com", None).await, Err(AppError::Forbidden(_))));
        sqlx::query("UPDATE users SET is_admin = TRUE WHERE id = $1").bind(someone.id).execute(&state.db).await.unwrap();
        test_email(&state, someone.id, "me@example.com", Some("http://home:8787")).await.unwrap();
        assert!(got.lock().unwrap().pop().unwrap().contains("Its mail settings work"));
    }
}
