use std::error::Error;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use taskboard_application::BoxError;
use tracing::error;

/// What a request answers when it cannot be served. The cause is for the log, never for the body.
pub enum ApiError {
    Internal(BoxError),
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    message: &'static str,
}

impl ApiError {
    pub fn internal(cause: impl Into<BoxError>) -> Self {
        ApiError::Internal(cause.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::Internal(cause) => {
                error!("{}", describe(cause.as_ref()));

                let body = ErrorBody {
                    code: "internal",
                    message: "the server could not complete the request",
                };
                (StatusCode::INTERNAL_SERVER_ERROR, Json(body)).into_response()
            }
        }
    }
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
