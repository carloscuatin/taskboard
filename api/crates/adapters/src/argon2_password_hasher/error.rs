use std::error::Error;
use std::fmt;

#[derive(Debug)]
pub enum Argon2Error {
    TaskFailed,
}

impl fmt::Display for Argon2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Argon2Error::TaskFailed => write!(f, "the password hashing task did not finish"),
        }
    }
}

impl Error for Argon2Error {}
