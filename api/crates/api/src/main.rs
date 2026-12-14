mod config;
mod server;

use std::env;
use std::error::Error;
use std::process::ExitCode;

use axum::Router;
use taskboard_adapters::PostgresDatabase;
use tokio::net::TcpListener;
use tracing::{error, info};

use config::Config;

// Inside the container it has to accept any address for Compose to publish the port.
const LISTEN_ADDRESS: &str = "0.0.0.0:8080";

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

    let listener = TcpListener::bind(LISTEN_ADDRESS).await?;
    let shutdown = server::shutdown_signal()?;
    info!("listening on {LISTEN_ADDRESS}");
    server::serve(listener, Router::new(), shutdown).await?;

    database.close().await;
    info!("database closed");

    Ok(())
}

/// The description of an error followed by the description of each of its causes.
fn describe(error: &dyn Error) -> String {
    let mut description = error.to_string();
    let mut cause = error.source();

    while let Some(next) = cause {
        description = format!("{description}: {next}");
        cause = next.source();
    }

    description
}
