mod error;

pub use error::ConfigError;

const DATABASE_URL: &str = "DATABASE_URL";

/// What the server reads from its environment. It has no `Debug`: the URL carries the password.
pub struct Config {
    pub database_url: String,
}

impl Config {
    pub fn from_env(read: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let database_url = read(DATABASE_URL).ok_or(ConfigError::Missing(DATABASE_URL))?;

        Ok(Self { database_url })
    }
}

#[cfg(test)]
mod tests;
