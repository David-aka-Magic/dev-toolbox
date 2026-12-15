use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use toolkit_sync::api::ErrorResponse;

/// Every way a request can fail. Each becomes a status code and a JSON
/// `{"error": "..."}` body that the app can show as it is.
#[derive(Debug)]
pub enum AppError {
    BadRequest(String),
    Unauthorized(String),
    Forbidden(String),
    Conflict(String),
    TooManyRequests(String),
    /// The database couldn't be reached.
    Unavailable(String),
    /// Logged in full; the person only sees a general message.
    Internal(String),
}

impl AppError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        AppError::BadRequest(msg.into())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, m),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, m),
            AppError::Conflict(m) => (StatusCode::CONFLICT, m),
            AppError::TooManyRequests(m) => (StatusCode::TOO_MANY_REQUESTS, m),
            AppError::Unavailable(m) => {
                tracing::error!("{m}");
                (StatusCode::SERVICE_UNAVAILABLE, "The server can't reach its database.".into())
            }
            AppError::Internal(m) => {
                tracing::error!("{m}");
                (StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the server.".into())
            }
        };
        (status, Json(ErrorResponse { error: message })).into_response()
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) => AppError::Unavailable(format!("database: {e}")),
            other => AppError::Internal(format!("database: {other}")),
        }
    }
}
