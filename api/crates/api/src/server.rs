use std::future::IntoFuture;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::oneshot;
use tokio::time::sleep;
use tracing::{info, warn};

/// Serves until `shutdown` completes, then gives the requests in flight up to `drain_limit` to
/// finish. Without a limit, a client that never finishes its request would keep the server from
/// stopping.
pub async fn serve(
    listener: TcpListener,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
    drain_limit: Duration,
) -> io::Result<()> {
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    let (asked_to_stop, stop_asked) = oneshot::channel();

    let server = axum::serve(listener, service).with_graceful_shutdown(async move {
        shutdown.await;
        let _ = asked_to_stop.send(());
    });
    let drain_deadline = async {
        let _ = stop_asked.await;
        sleep(drain_limit).await;
    };

    // The connections still open when the limit wins are closed as the process exits.
    tokio::select! {
        result = server.into_future() => result,
        () = drain_deadline => {
            warn!("requests still running after {drain_limit:?}, stopping anyway");
            Ok(())
        }
    }
}

/// Completes on the first Ctrl-C or SIGTERM. The handlers are installed when this is called, not
/// when the returned future is first awaited, so no signal is missed in between.
pub fn shutdown_signal() -> io::Result<impl Future<Output = ()> + Send + 'static> {
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;

    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        info!("shutting down");
    })
}

#[cfg(test)]
mod tests;
