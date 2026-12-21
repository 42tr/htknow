use std::num::ParseIntError;

use axum::{
    Json, http::StatusCode, response::{IntoResponse, Response}
};
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("BadRequest: {0}")]
    BadRequest(String),
    #[error("Conflict: {0}")]
    Conflict(String),
    #[error("PayloadTooLarge: {0}")]
    PayloadTooLarge(String),
    #[error("Forbidden: {0}")]
    Forbidden(String),
    #[error("NotFound: {0}")]
    NotFound(String),
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("System error: {0}")]
    System(#[from] std::io::Error),
    #[error("Internal error: {0}")]
    Internal(String),
}

impl From<axum::extract::multipart::MultipartError> for ApiError {
    fn from(e: axum::extract::multipart::MultipartError) -> Self {
        match e.status() {
            StatusCode::PAYLOAD_TOO_LARGE => ApiError::PayloadTooLarge("Upload exceeds the size limit".to_string()),
            status if status.is_client_error() => ApiError::BadRequest(e.body_text()),
            _ => ApiError::Internal(format!("Multipart error: {e}")),
        }
    }
}

impl From<ParseIntError> for ApiError {
    fn from(e: ParseIntError) -> Self {
        ApiError::BadRequest(format!("Int error: {}", e))
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        ApiError::Internal(format!("Internal error: {}", e))
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        ApiError::BadRequest(format!("JSON error: {}", e))
    }
}

/// Standardized JSON body returned for errors.
#[derive(Serialize)]
struct ErrorBody {
    code: u16,
    error: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // Map each error variant to an HTTP status code and message.
        let (status, message) = match self {
            ApiError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg),
            ApiError::Conflict(msg) => (StatusCode::CONFLICT, msg),
            ApiError::PayloadTooLarge(msg) => (StatusCode::PAYLOAD_TOO_LARGE, msg),
            ApiError::Forbidden(msg) => (StatusCode::FORBIDDEN, msg),
            ApiError::NotFound(msg) => (StatusCode::NOT_FOUND, msg),
            ApiError::Database(_) | ApiError::System(_) => {
                log::error!("{self}");
                (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error".into())
            }
            ApiError::Internal(msg) => {
                log::error!("Internal error: {}", msg);
                (StatusCode::INTERNAL_SERVER_ERROR, msg)
            }
        };

        let body = ErrorBody { code: status.as_u16(), error: message };

        (status, Json(body)).into_response()
    }
}

/// Convenience alias for handlers' return type.
pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    /// Helper to create a generic internal error (also logs).
    pub fn internal<M: Into<String>>(msg: M) -> Self {
        let msg = msg.into();
        log::error!("Internal error created: {}", msg);
        ApiError::Internal(msg)
    }
}
