use std::fmt;

/// Why a name was refused as an identifier.
///
/// Building a statement cannot fail in any other way. An error from the database comes back as
/// the host's own error type, [`Connection::Error`](crate::Connection::Error).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The name is empty.
    EmptyIdentifier,
    /// The name contains a NUL byte, which no quoting makes safe.
    NulInIdentifier,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::EmptyIdentifier => write!(f, "an identifier must not be empty"),
            Error::NulInIdentifier => write!(f, "an identifier must not contain a NUL byte"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T, E = Error> = std::result::Result<T, E>;
