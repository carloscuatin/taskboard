use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware::from_fn_with_state;
use axum::routing::post;
use taskboard_application::{PasswordHasher, RegisterUser, UserRepository};

use crate::rate_limit::{ClientLimiter, limit_by_client};
use crate::register::register;

// Room for the longest email and password a request may carry, even escaped.
const MAX_BODY_BYTES: usize = 4096;

/// What the handlers share. Every request gets a clone, so the use cases sit behind an `Arc`.
pub struct AppState<R, H> {
    pub register_user: Arc<RegisterUser<R, H>>,
}

// Written by hand: the derived one would require the ports themselves to be `Clone`.
impl<R, H> Clone for AppState<R, H> {
    fn clone(&self) -> Self {
        Self {
            register_user: Arc::clone(&self.register_user),
        }
    }
}

pub fn router<R, H>(
    register_user: RegisterUser<R, H>,
    registration_limiter: Arc<ClientLimiter>,
) -> Router
where
    R: UserRepository + 'static,
    H: PasswordHasher + 'static,
{
    let state = AppState {
        register_user: Arc::new(register_user),
    };

    // The last layer added runs first: a client over its budget is turned away before its body is
    // read.
    let register_route = post(register::<R, H>)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .route_layer(from_fn_with_state(registration_limiter, limit_by_client));

    Router::new()
        .route("/auth/register", register_route)
        .with_state(state)
}
