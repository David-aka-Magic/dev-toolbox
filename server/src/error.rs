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
    NotFound(String),
    Conflict(String),
    TooManyRequests(String),
    /// The mail server turned an email away, or couldn't be reached. Shown as it is.
    MailFailed(String),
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
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            AppError::Conflict(m) => (StatusCode::CONFLICT, m),
            AppError::TooManyRequests(m) => (StatusCode::TOO_MANY_REQUESTS, m),
            AppError::MailFailed(m) => (StatusCode::BAD_GATEWAY, m),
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

/// A JSON request body, like `axum::Json`, except that a body that isn't
/// valid answers with the API's own `{"error": ...}` instead of plain text.
#[derive(axum::extract::FromRequest)]
#[from_request(via(axum::Json), rejection(AppError))]
pub struct Body<T>(pub T);

/// A query string, like `axum::extract::Query`, with the same kind of errors as [`Body`].
#[derive(axum::extract::FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(AppError))]
pub struct Query<T>(pub T);

/// Parts of the address, such as a project's ID, with the same kind of errors as [`Body`].
#[derive(axum::extract::FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(AppError))]
pub struct Path<T>(pub T);

impl From<axum::extract::rejection::PathRejection> for AppError {
    fn from(rejection: axum::extract::rejection::PathRejection) -> Self {
        AppError::BadRequest(format!("The request's address isn't right: {}", rejection.body_text()))
    }
}

impl From<axum::extract::rejection::JsonRejection> for AppError {
    fn from(rejection: axum::extract::rejection::JsonRejection) -> Self {
        AppError::BadRequest(format!("The request's body isn't right: {}", rejection.body_text()))
    }
}

impl From<axum::extract::rejection::QueryRejection> for AppError {
    fn from(rejection: axum::extract::rejection::QueryRejection) -> Self {
        AppError::BadRequest(format!("The request's address isn't right: {}", rejection.body_text()))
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
