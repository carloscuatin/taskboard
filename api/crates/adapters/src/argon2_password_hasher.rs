mod error;

pub use error::Argon2Error;

/// Hashing takes tens of milliseconds of CPU without yielding, which would stall every
/// request sharing an async thread.
async fn run_blocking<F, T>(work: F) -> Result<T, Argon2Error>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    // The join error of a panic prints the panic message, which could carry the password.
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Argon2Error::TaskFailed)
}

#[cfg(test)]
mod tests;
