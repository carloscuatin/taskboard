use std::error::Error;
use std::fmt;

use argon2::password_hash::{self, phc};

#[derive(Debug)]
pub enum Argon2Error {
    Hashing(password_hash::Error),
    TaskFailed,
    UnreadableHash(phc::Error),
}

impl fmt::Display for Argon2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Argon2Error::Hashing(_) => write!(f, "argon2 could not process the password"),
            Argon2Error::TaskFailed => write!(f, "the password hashing task did not finish"),
            Argon2Error::UnreadableHash(_) => write!(f, "the password hash could not be read"),
        }
    }
}

impl Error for Argon2Error {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Argon2Error::Hashing(cause) => Some(cause),
            Argon2Error::TaskFailed => None,
            Argon2Error::UnreadableHash(cause) => Some(cause),
        }
    }
}
