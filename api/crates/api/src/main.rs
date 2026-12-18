mod config;
mod error;
mod rate_limit;
mod register;
mod router;
mod server;

#[cfg(test)]
mod test_support;

use std::env;
use std::error::Error;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use governor::clock::DefaultClock;
use taskboard_adapters::{Argon2PasswordHasher, PostgresDatabase};
use taskboard_application::RegisterUser;
use tokio::net::TcpListener;
use tracing::{error, info};

use config::Config;
use error::describe;
use rate_limit::{ClientLimiter, forget_idle_periodically, registration_quota};
use router::router;

// Inside the container it has to accept any address for Compose to publish the port.
const LISTEN_ADDRESS: &str = "0.0.0.0:8080";

// Shorter than the `stop_grace_period` of compose.yaml, so that the database is closed before the
// process is killed.
const DRAIN_LIMIT: Duration = Duration::from_secs(8);

// `main` returns an exit code, not a `Result`: a returned error is printed with `Debug`, which may
// show more than its description.
#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt().init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(cause) => {
            error!("{}", describe(cause.as_ref()));
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let config = Config::from_env(|name| env::var(name).ok())?;

    let database = PostgresDatabase::connect(&config.database_url).await?;
    database.migrate().await?;
    info!("migrations applied");

    let register_user = RegisterUser::new(database.user_repository(), Argon2PasswordHasher::new());
    let limiter = Arc::new(ClientLimiter::new(
        registration_quota(),
        DefaultClock::default(),
    ));
    tokio::spawn(forget_idle_periodically(Arc::clone(&limiter)));
    let app = router(register_user, limiter);

    let listener = TcpListener::bind(LISTEN_ADDRESS).await?;
    let shutdown = server::shutdown_signal()?;
    info!("listening on {LISTEN_ADDRESS}");
    server::serve(listener, app, shutdown, DRAIN_LIMIT).await?;

    database.close().await;
    info!("database closed");

    Ok(())
}
