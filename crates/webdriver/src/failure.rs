//! The errors of WebDriver.

use everytest_protocol::{ErrorCode, PluginError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    ClickIntercepted,
    InvalidArgument,
    InvalidElementState,
    InvalidSelector,
    InvalidSession,
    NoSuchAlert,
    NoSuchContext,
    NoSuchElement,
    NoSuchWindow,
    NotInteractable,
    Script,
    ScriptTimeout,
    SessionNotCreated,
    StaleElement,
    Timeout,
    UnknownCommand,
    UnknownError,
    UnsupportedOperation,
}

impl Kind {
    /// Its name and the status of the answer.
    pub fn told(self) -> (&'static str, u16) {
        match self {
            Self::ClickIntercepted => ("element click intercepted", 400),
            Self::InvalidArgument => ("invalid argument", 400),
            Self::InvalidElementState => ("invalid element state", 400),
            Self::InvalidSelector => ("invalid selector", 400),
            Self::InvalidSession => ("invalid session id", 404),
            Self::NoSuchAlert => ("no such alert", 404),
            Self::NoSuchContext => ("no such context", 404),
            Self::NoSuchElement => ("no such element", 404),
            Self::NoSuchWindow => ("no such window", 404),
            Self::NotInteractable => ("element not interactable", 400),
            Self::Script => ("javascript error", 500),
            Self::ScriptTimeout => ("script timeout", 500),
            Self::SessionNotCreated => ("session not created", 500),
            Self::StaleElement => ("stale element reference", 404),
            Self::Timeout => ("timeout", 500),
            Self::UnknownCommand => ("unknown command", 404),
            Self::UnknownError => ("unknown error", 500),
            Self::UnsupportedOperation => ("unsupported operation", 500),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Failure {
    pub kind: Kind,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
    pub fn argument(message: impl Into<String>) -> Self {
        Self::new(Kind::InvalidArgument, message)
    }
    pub fn selector(message: impl Into<String>) -> Self {
        Self::new(Kind::InvalidSelector, message)
    }
    pub fn unknown(message: impl Into<String>) -> Self {
        Self::new(Kind::UnknownError, message)
    }
}

impl From<PluginError> for Failure {
    fn from(error: PluginError) -> Self {
        let kind = match error.code {
            ErrorCode::Invalid => Kind::InvalidArgument,
            ErrorCode::Unsupported => Kind::UnknownCommand,
            ErrorCode::Timeout | ErrorCode::Closed | ErrorCode::Internal => Kind::UnknownError,
        };
        Self::new(kind, error.message)
    }
}
