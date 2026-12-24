//! One error type for web and MCP. The message is shown to people and therefore German.

use std::borrow::Cow;

#[derive(Debug)]
pub enum Error {
    /// Input or rule violation (400).
    Invalid(&'static str),
    /// Like `Invalid`, for a message that states a value such as the limit (400).
    InvalidText(String),
    /// Invalid input of one field (400); the interface shows the message there.
    Field {
        field: Cow<'static, str>,
        organizer: Option<u64>,
        message: Cow<'static, str>,
    },
    NotSignedIn,
    Forbidden(&'static str),
    NotFound,
    TooManyAttempts,
    Database(sqlx::Error),
    /// The database cannot be reached (503).
    Unavailable,
}

impl Error {
    pub fn status(&self) -> u16 {
        match self {
            Error::Invalid(_) | Error::InvalidText(_) | Error::Field { .. } => 400,
            Error::NotSignedIn => 401,
            Error::Forbidden(_) => 403,
            Error::NotFound => 404,
            Error::TooManyAttempts => 429,
            Error::Database(_) => 500,
            Error::Unavailable => 503,
        }
    }

    /// Names the field a rule is about; other errors stay as they are.
    pub fn at(self, field: &'static str) -> Self {
        match self {
            Error::Invalid(message) => Error::Field {
                field: field.into(),
                organizer: None,
                message: message.into(),
            },
            Error::InvalidText(message) => Error::Field {
                field: field.into(),
                organizer: None,
                message: message.into(),
            },
            e => e,
        }
    }

    /// Names the organizer whose field it is.
    pub fn of(self, id: u64) -> Self {
        match self {
            Error::Field { field, message, .. } => Error::Field {
                field,
                organizer: Some(id),
                message,
            },
            e => e,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Error::Invalid(m) | Error::Forbidden(m) => m,
            Error::InvalidText(m) => m,
            Error::Field { message, .. } => message,
            Error::NotSignedIn => "Bitte melden Sie sich an.",
            Error::NotFound => "Das gibt es nicht (mehr).",
            Error::TooManyAttempts => "Zu viele Versuche. Bitte warten Sie eine Viertelstunde.",
            Error::Unavailable => {
                "Die Datenbank antwortet nicht. Bitte geben Sie der Person Bescheid, die den Server betreut."
            }
            Error::Database(_) => {
                "Das hat gerade nicht geklappt. Bitte versuchen Sie es noch einmal."
            }
        }
    }
}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "database error");
        match e {
            sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => {
                Error::Unavailable
            }
            e => Error::Database(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
