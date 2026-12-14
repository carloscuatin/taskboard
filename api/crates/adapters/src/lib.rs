mod argon2_password_hasher;
mod postgres_database;
mod postgres_user_repository;

#[cfg(test)]
mod test_support;

pub use argon2_password_hasher::{Argon2Error, Argon2PasswordHasher};
pub use postgres_database::{PostgresDatabase, PostgresDatabaseError};
pub use postgres_user_repository::{PostgresError, PostgresUserRepository};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_builds() {
        assert_eq!(env!("CARGO_PKG_NAME"), "taskboard-adapters");
    }
}
