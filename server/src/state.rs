use std::sync::{Arc, Mutex};

use sqlx::PgPool;

use crate::auth::{new_readable_code, LoginLimiter};
use crate::live::Live;
use crate::mail::Mailer;

/// What every request handler can reach. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    /// The one-time code for making the first admin, while the server has no accounts.
    pub setup_code: Arc<Mutex<Option<String>>>,
    pub login_limiter: Arc<LoginLimiter>,
    /// Sends invite emails, when the host gave mail settings (mail.rs).
    pub mailer: Option<Arc<Mailer>>,
    /// The apps connected for live updates (live.rs).
    pub live: Arc<Live>,
}

impl AppState {
    /// When the server has no accounts yet, makes a setup code and prints it in
    /// the log. Only someone who can see the log (the person running the server)
    /// can then make the admin account, even if a friend's app reaches it first.
    pub async fn new(db: PgPool, mailer: Option<Mailer>) -> Result<Self, sqlx::Error> {
        let has_users: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&db).await?;
        let setup_code = if has_users {
            None
        } else {
            let code = new_readable_code();
            tracing::warn!("This server has no accounts yet. Make the admin account in the app with this setup code: {code}");
            Some(code)
        };
        Ok(Self {
            db,
            setup_code: Arc::new(Mutex::new(setup_code)),
            login_limiter: Arc::new(LoginLimiter::new()),
            mailer: mailer.map(Arc::new),
            live: Arc::default(),
        })
    }

    #[cfg(test)]
    pub fn for_tests(db: PgPool, mailer: Option<Mailer>) -> Self {
        Self {
            db,
            setup_code: Arc::new(Mutex::new(None)),
            login_limiter: Arc::new(LoginLimiter::new()),
            mailer: mailer.map(Arc::new),
            live: Arc::default(),
        }
    }
}
