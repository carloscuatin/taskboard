use std::error::Error;
use std::fmt;

use sqlx::migrate::MigrateError;

use crate::PostgresError;

#[derive(Debug)]
pub enum PostgresDatabaseError {
    Connect(PostgresError),
    Migrate(Box<dyn Error + Send + Sync>),
}

// The variants that carry a database error reduce it first, so that no row value reaches a log. The
// others only name migration versions and the migrations themselves.
impl From<MigrateError> for PostgresDatabaseError {
    fn from(error: MigrateError) -> Self {
        match error {
            MigrateError::Execute(cause) | MigrateError::ExecuteMigration(cause, _) => {
                PostgresDatabaseError::Migrate(PostgresError::from(cause).into())
            }
            other => PostgresDatabaseError::Migrate(other.into()),
        }
    }
}

impl fmt::Display for PostgresDatabaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PostgresDatabaseError::Connect(_) => write!(f, "could not connect to the database"),
            PostgresDatabaseError::Migrate(_) => write!(f, "could not apply the migrations"),
        }
    }
}

impl Error for PostgresDatabaseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            PostgresDatabaseError::Connect(cause) => Some(cause),
            PostgresDatabaseError::Migrate(cause) => Some(cause.as_ref()),
        }
    }
}
