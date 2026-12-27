use std::error::Error;
use std::fmt;

#[derive(Debug)]
pub enum ConfigError {
    Missing(&'static str),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Missing(variable) => {
                write!(f, "the {variable} environment variable is not set")
            }
        }
    }
}

impl Error for ConfigError {}
