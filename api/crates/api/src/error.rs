use std::error::Error;
use std::time::Duration;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use taskboard_application::BoxError;
use taskboard_domain::{EmailError, PasswordError};
use tracing::error;

/// What a request answers when it cannot be served. No variant repeats what was received, and the
/// cause of an internal failure is for the log, never for the body.
pub enum ApiError {
    /// The status says what was wrong with the body: not JSON, broken, or the wrong fields.
    InvalidBody(StatusCode),
    BodyTooLarge,
    InvalidEmail(EmailError),
    InvalidPassword(PasswordError),
    /// How long the client has to wait.
    TooManyRequests(Duration),
    Internal(BoxError),
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
}

impl ApiError {
    pub fn internal(cause: impl Into<BoxError>) -> Self {
        ApiError::Internal(cause.into())
    }
}

// The text of a rejection is dropped: it can quote the body, password included.
impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        match rejection.status() {
            StatusCode::PAYLOAD_TOO_LARGE => ApiError::BodyTooLarge,
            status => ApiError::InvalidBody(status),
        }
    }
}

impl From<EmailError> for ApiError {
    fn from(error: EmailError) -> Self {
        ApiError::InvalidEmail(error)
    }
}

impl From<PasswordError> for ApiError {
    fn from(error: PasswordError) -> Self {
        ApiError::InvalidPassword(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            ApiError::InvalidBody(status) => (
                status,
                "invalid_body",
                "the body is not the expected JSON object".to_owned(),
            ),
            ApiError::BodyTooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                "the body is too large".to_owned(),
            ),
            ApiError::InvalidEmail(error) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_email",
                error.to_string(),
            ),
            ApiError::InvalidPassword(error) => {
                let code = match error {
                    PasswordError::TooShort => "password_too_short",
                    PasswordError::TooLong => "password_too_long",
                };
                (StatusCode::UNPROCESSABLE_ENTITY, code, error.to_string())
            }
            ApiError::TooManyRequests(wait) => return too_many_requests(wait),
            ApiError::Internal(cause) => {
                error!("{}", describe(cause.as_ref()));
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "the server could not complete the request".to_owned(),
                )
            }
        };

        (status, Json(ErrorBody { code, message })).into_response()
    }
}

fn too_many_requests(wait: Duration) -> Response {
    // Rounded up, so that a client that waits this long is not turned away again.
    let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    let body = ErrorBody {
        code: "too_many_requests",
        message: "too many requests, try again later".to_owned(),
    };

    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, seconds.to_string())],
        Json(body),
    )
        .into_response()
}

/// The description of an error followed by the description of each of its causes.
pub fn describe(error: &dyn Error) -> String {
    let mut description = error.to_string();
    let mut cause = error.source();

    while let Some(next) = cause {
        description = format!("{description}: {next}");
        cause = next.source();
    }

    description
}
