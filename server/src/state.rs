use std::sync::{Arc, Mutex};

use sqlx::PgPool;

use crate::auth::{new_readable_code, LoginLimiter};

/// What every request handler can reach. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    /// The one-time code for making the first admin, while the server has no accounts.
    pub setup_code: Arc<Mutex<Option<String>>>,
    pub login_limiter: Arc<LoginLimiter>,
}

impl AppState {
    /// When the server has no accounts yet, makes a setup code and prints it in
    /// the log. Only someone who can see the log (the person running the server)
    /// can then make the admin account, even if a friend's app reaches it first.
    pub async fn new(db: PgPool) -> Result<Self, sqlx::Error> {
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
        })
    }
}
