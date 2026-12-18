mod error;

pub use error::PostgresDatabaseError;

use sqlx::PgPool;

use super::{PostgresError, PostgresUserRepository};

/// The connection pool, wrapped so that no other crate names a type of the database library.
#[derive(Debug, Clone)]
pub struct PostgresDatabase {
    pool: PgPool,
}

impl PostgresDatabase {
    pub async fn connect(url: &str) -> Result<Self, PostgresDatabaseError> {
        let pool = PgPool::connect(url)
            .await
            .map_err(|error| PostgresDatabaseError::Connect(PostgresError::from(error)))?;

        Ok(Self { pool })
    }

    pub async fn migrate(&self) -> Result<(), PostgresDatabaseError> {
        sqlx::migrate!().run(&self.pool).await?;

        Ok(())
    }

    pub fn user_repository(&self) -> PostgresUserRepository {
        PostgresUserRepository::new(self.pool.clone())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(test)]
mod tests;
