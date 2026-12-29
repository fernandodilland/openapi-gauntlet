use std::fmt;

/// Why an `OpenAPI` document cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The document is not `OpenAPI` 3.0 or 3.1.
    Version(String),
    /// A reference leads nowhere, to itself or to another document.
    Reference(String),
    /// A schema is not valid.
    Schema {
        /// Where it is used, such as `GET /users`.
        operation: String,
        /// What is wrong with it.
        message: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Version(version) => {
                write!(
                    f,
                    "expected an OpenAPI 3.0 or 3.1 document, found version {version:?}"
                )
            }
            Self::Reference(reference) => write!(f, "cannot resolve the reference {reference:?}"),
            Self::Schema { operation, message } => {
                write!(f, "invalid schema in {operation}: {message}")
            }
        }
    }
}

impl std::error::Error for Error {}
