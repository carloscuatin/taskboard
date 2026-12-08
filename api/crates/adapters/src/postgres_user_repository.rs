mod error;

pub use error::PostgresError;

use sqlx::PgPool;
use taskboard_application::{AddUserError, BoxError, UserRepository};
use taskboard_domain::{Email, PasswordHash, User, UserId};

#[derive(Debug, Clone)]
pub struct PostgresUserRepository {
    pool: PgPool,
}

impl PostgresUserRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl UserRepository for PostgresUserRepository {
    async fn add(&self, email: &Email, password_hash: &PasswordHash) -> Result<(), AddUserError> {
        let result = sqlx::query!(
            r#"
            INSERT INTO users (email, password_hash)
            VALUES ($1, $2)
            ON CONFLICT (email) DO NOTHING
            "#,
            email.as_str(),
            password_hash.as_str()
        )
        .execute(&self.pool)
        .await
        .map_err(|error| AddUserError::Unexpected(PostgresError::from(error).into()))?;

        if result.rows_affected() == 0 {
            return Err(AddUserError::EmailTaken);
        }

        Ok(())
    }

    async fn find_by_email(&self, email: &Email) -> Result<Option<User>, BoxError> {
        let row = sqlx::query!(
            "SELECT id, password_hash FROM users WHERE email = $1",
            email.as_str()
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(PostgresError::from)?;

        Ok(row.map(|row| {
            User::new(
                UserId::from_u128(row.id.as_u128()),
                email.clone(),
                PasswordHash::new(row.password_hash),
            )
        }))
    }
}

#[cfg(test)]
mod tests;
