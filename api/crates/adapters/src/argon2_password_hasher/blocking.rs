use std::sync::Arc;

use tokio::sync::Semaphore;

use super::Argon2Error;

/// Hashing takes tens of milliseconds of CPU without yielding, which would stall every
/// request sharing an async thread. The work waits for one of the `slots` before it starts.
pub(super) async fn run_blocking<F, T>(slots: &Arc<Semaphore>, work: F) -> Result<T, Argon2Error>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let slot = Arc::clone(slots)
        .acquire_owned()
        .await
        .expect("the semaphore is never closed");

    // The join error of a panic prints the panic message, which could carry the password.
    tokio::task::spawn_blocking(move || {
        // Held by the work and not by this future: dropping the future does not stop the work,
        // which keeps its memory until it ends.
        let _slot = slot;
        work()
    })
    .await
    .map_err(|_| Argon2Error::TaskFailed)
}
