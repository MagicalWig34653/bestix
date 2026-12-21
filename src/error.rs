//! One error type for web and MCP. The message is shown to people and therefore German.

#[derive(Debug)]
pub enum Error {
    /// Input or rule violation (400).
    Invalid(&'static str),
    NotSignedIn,
    Forbidden(&'static str),
    NotFound,
    TooManyAttempts,
    Database(sqlx::Error),
}

impl Error {
    pub fn status(&self) -> u16 {
        match self {
            Error::Invalid(_) => 400,
            Error::NotSignedIn => 401,
            Error::Forbidden(_) => 403,
            Error::NotFound => 404,
            Error::TooManyAttempts => 429,
            Error::Database(_) => 500,
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Error::Invalid(m) | Error::Forbidden(m) => m,
            Error::NotSignedIn => "Bitte melden Sie sich an.",
            Error::NotFound => "Das gibt es nicht (mehr).",
            Error::TooManyAttempts => "Zu viele Versuche. Bitte warten Sie eine Viertelstunde.",
            Error::Database(_) => {
                "Das hat gerade nicht geklappt. Bitte versuchen Sie es noch einmal."
            }
        }
    }
}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "database error");
        Error::Database(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
