mod error;

pub use error::Argon2Error;

use argon2::password_hash::{self, PasswordHasher as _, PasswordVerifier as _, phc};
use argon2::{Algorithm, Argon2, Params, Version};
use taskboard_application::{BoxError, PasswordHasher, PasswordVerifier};
use taskboard_domain::{Password, PasswordHash};

#[derive(Debug, Clone)]
pub struct Argon2PasswordHasher {
    argon2: Argon2<'static>,
}

impl Argon2PasswordHasher {
    // The OWASP minimum for argon2id, written out so that a new library default cannot
    // change the cost of new hashes unnoticed.
    const MEMORY_KIB: u32 = 19 * 1024;
    const ITERATIONS: u32 = 2;
    const PARALLELISM: u32 = 1;

    const DECOY_TEXT: &str = "text behind the decoy hash";

    pub fn new() -> Self {
        let params = Params::new(Self::MEMORY_KIB, Self::ITERATIONS, Self::PARALLELISM, None)
            .expect("the recommended cost is within the limits of argon2");
        Self::with_params(params)
    }

    /// A login verifies an unknown email against this hash, so that it costs the same as a
    /// known one. It is computed here because a hash written by hand would keep its old cost.
    pub async fn decoy_hash(&self) -> Result<PasswordHash, BoxError> {
        let password = Password::parse(Self::DECOY_TEXT.to_string())
            .expect("the decoy text meets the password policy");

        self.hash(password).await
    }

    // Private so that no caller outside the crate can lower the cost.
    fn with_params(params: Params) -> Self {
        Self {
            argon2: Argon2::new(Algorithm::Argon2id, Version::V0x13, params),
        }
    }
}

impl Default for Argon2PasswordHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl PasswordHasher for Argon2PasswordHasher {
    async fn hash(&self, password: Password) -> Result<PasswordHash, BoxError> {
        let argon2 = self.argon2.clone();

        let hash = run_blocking(move || {
            argon2
                .hash_password(password.expose().as_bytes())
                .map(|hash| PasswordHash::new(hash.to_string()))
        })
        .await?
        .map_err(Argon2Error::Hashing)?;

        Ok(hash)
    }
}

impl PasswordVerifier for Argon2PasswordHasher {
    async fn verify(&self, password: Password, hash: &PasswordHash) -> Result<bool, BoxError> {
        let argon2 = self.argon2.clone();
        let hash = hash.clone();

        let result = run_blocking(move || {
            let parsed_hash =
                phc::PasswordHash::new(hash.as_str()).map_err(Argon2Error::UnreadableHash)?;

            match argon2.verify_password(password.expose().as_bytes(), &parsed_hash) {
                Ok(()) => Ok(true),
                Err(password_hash::Error::PasswordInvalid) => Ok(false),
                Err(error) => Err(Argon2Error::Hashing(error)),
            }
        })
        .await?;

        Ok(result?)
    }
}

/// Hashing takes tens of milliseconds of CPU without yielding, which would stall every
/// request sharing an async thread.
async fn run_blocking<F, T>(work: F) -> Result<T, Argon2Error>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    // The join error of a panic prints the panic message, which could carry the password.
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Argon2Error::TaskFailed)
}

#[cfg(test)]
mod tests;
