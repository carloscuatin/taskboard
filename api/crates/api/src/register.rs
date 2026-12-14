use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use serde::Deserialize;
use taskboard_application::{PasswordHasher, RegisterUserError, UserRepository};
use taskboard_domain::{Email, Password};

use crate::error::ApiError;
use crate::router::AppState;

/// It has no `Debug`, because it carries the password in clear text.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterRequest {
    email: String,
    password: String,
}

/// A taken email answers exactly like a new one, and leaves no log line, so that registering does
/// not tell who has an account.
pub async fn register<R, H>(
    State(state): State<AppState<R, H>>,
    body: Result<Json<RegisterRequest>, JsonRejection>,
) -> Result<StatusCode, ApiError>
where
    R: UserRepository + 'static,
    H: PasswordHasher + 'static,
{
    let Json(request) = body?;
    let email = Email::parse(&request.email)?;
    let password = Password::parse(request.password)?;

    match state.register_user.execute(email, password).await {
        Ok(()) | Err(RegisterUserError::EmailAlreadyRegistered) => Ok(StatusCode::ACCEPTED),
        Err(error @ RegisterUserError::Unexpected(_)) => Err(ApiError::internal(error)),
    }
}

#[cfg(test)]
mod tests;
