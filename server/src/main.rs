//! toolkit-server: the Dev Toolkit team server. See docs/team-server-plan.md.
//!
//! Settings come from environment variables:
//! - `DATABASE_URL` (required): the Postgres database, such as `postgres://user:pass@db:5432/toolkit`.
//! - `BIND_ADDR`: where to listen. Defaults to `0.0.0.0:8787`.
//! - `RUST_LOG`: how much to log. Defaults to `toolkit_server=info,tower_http=info`.
//! - `SMTP_HOST` and the rest, for sending invites by email: see mail.rs.

mod accounts;
mod auth;
mod error;
mod live;
mod mail;
mod routes;
mod sharing;
mod state;
mod sync;
#[cfg(test)]
mod testing;

use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::state::AppState;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("toolkit_server=info,tower_http=info")),
        )
        // Colours only in a terminal, so `docker compose logs` shows plain text.
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();

    let database_url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL isn't set. It names the Postgres database to use.")?;
    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8787".into());

    let db = connect(&database_url).await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    tracing::info!("Database is up to date.");

    let mailer = mail::Mailer::from_env()?;
    if mailer.is_none() {
        tracing::info!("Email: off, so invites are codes only. Set SMTP_HOST and the rest to send them by email.");
    }
    let state = AppState::new(db, mailer).await?;
    let app = routes::router(state).layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!("toolkit-server {} is listening on {bind_addr}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()).await?;
    tracing::info!("Stopped.");
    Ok(())
}

/// Postgres can take a few seconds to start alongside the server, so this keeps
/// trying for about 30 seconds before giving up.
async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    let mut tries = 0;
    loop {
        match PgPoolOptions::new().max_connections(10).acquire_timeout(Duration::from_secs(5)).connect(url).await {
            Ok(pool) => return Ok(pool),
            Err(e) if tries < 15 => {
                tries += 1;
                tracing::info!("Waiting for the database ({e})");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Stops on Ctrl+C, or when Docker asks the container to stop (SIGTERM).
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
