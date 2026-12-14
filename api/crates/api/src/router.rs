use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::post;
use taskboard_application::{PasswordHasher, RegisterUser, UserRepository};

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

pub fn router<R, H>(register_user: RegisterUser<R, H>) -> Router
where
    R: UserRepository + 'static,
    H: PasswordHasher + 'static,
{
    let state = AppState {
        register_user: Arc::new(register_user),
    };

    let register_route = post(register::<R, H>).layer(DefaultBodyLimit::max(MAX_BODY_BYTES));

    Router::new()
        .route("/auth/register", register_route)
        .with_state(state)
}
