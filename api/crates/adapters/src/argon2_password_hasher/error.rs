use std::error::Error;
use std::fmt;

use argon2::password_hash;

#[derive(Debug)]
pub enum Argon2Error {
    Hashing(password_hash::Error),
    TaskFailed,
}

impl fmt::Display for Argon2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Argon2Error::Hashing(_) => write!(f, "argon2 could not process the password"),
            Argon2Error::TaskFailed => write!(f, "the password hashing task did not finish"),
        }
    }
}

impl Error for Argon2Error {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Argon2Error::Hashing(cause) => Some(cause),
            Argon2Error::TaskFailed => None,
        }
    }
}
