use std::error::Error;
use std::fmt;

#[derive(Debug)]
pub enum PostgresError {
    Database {
        code: Option<String>,
        constraint: Option<String>,
    },
    Driver(sqlx::Error),
}

// A database error is reduced to its code and constraint: Postgres repeats the values of the
// failing row in its detail and in some messages, and errors end up in logs.
impl From<sqlx::Error> for PostgresError {
    fn from(error: sqlx::Error) -> Self {
        match error.as_database_error() {
            Some(database) => PostgresError::Database {
                code: database.code().map(|code| code.into_owned()),
                constraint: database.constraint().map(str::to_owned),
            },
            None => PostgresError::Driver(error),
        }
    }
}

impl fmt::Display for PostgresError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PostgresError::Database { code, constraint } => write!(
                f,
                "the database rejected the statement (code {}, constraint {})",
                code.as_deref().unwrap_or("unknown"),
                constraint.as_deref().unwrap_or("none")
            ),
            PostgresError::Driver(_) => write!(f, "the database driver failed"),
        }
    }
}

impl Error for PostgresError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            PostgresError::Database { .. } => None,
            PostgresError::Driver(cause) => Some(cause),
        }
    }
}
