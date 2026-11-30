use tokio::runtime::Builder;

/// Runs a future on a real runtime: unlike the single poll the application doubles need,
/// blocking work finishes on another thread and the future has to wait for it.
pub fn run<F: Future>(future: F) -> F::Output {
    Builder::new_current_thread()
        .build()
        .expect("builds a test runtime")
        .block_on(future)
}
