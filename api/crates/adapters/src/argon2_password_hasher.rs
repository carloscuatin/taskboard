mod blocking;
mod error;

pub use error::Argon2Error;

use std::sync::Arc;

use argon2::password_hash::{self, PasswordHasher as _, PasswordVerifier as _, phc};
use argon2::{Algorithm, Argon2, Params, Version};
use taskboard_application::{BoxError, PasswordHasher, PasswordVerifier};
use taskboard_domain::{Password, PasswordHash};
use tokio::sync::Semaphore;

use blocking::run_blocking;

#[derive(Debug, Clone)]
pub struct Argon2PasswordHasher {
    argon2: Argon2<'static>,
    // Behind an `Arc` so that every copy of the hasher counts against the same limit.
    slots: Arc<Semaphore>,
}

impl Argon2PasswordHasher {
    // The OWASP minimum for argon2id, written out so that a new library default cannot
    // change the cost of new hashes unnoticed.
    const MEMORY_KIB: u32 = 19 * 1024;
    const ITERATIONS: u32 = 2;
    const PARALLELISM: u32 = 1;

    // Each hash holds `MEMORY_KIB` while it runs, so this bounds them to about 76 MiB.
    const MAX_CONCURRENT_HASHES: usize = 4;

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
            slots: Arc::new(Semaphore::new(Self::MAX_CONCURRENT_HASHES)),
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

        let hash = run_blocking(&self.slots, move || {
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

        let result = run_blocking(&self.slots, move || {
            let parsed_hash =
                phc::PasswordHash::new(hash.as_str()).map_err(Argon2Error::UnreadableHash)?;

            // Without a salt or an output the library has nothing to compute and answers
            // that the password is wrong, which would hide a damaged hash.
            let (Some(_), Some(_)) = (&parsed_hash.salt, &parsed_hash.hash) else {
                return Err(Argon2Error::UnreadableHash(phc::Error::MissingField));
            };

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

#[cfg(test)]
mod tests;
