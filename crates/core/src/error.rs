use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error("the settings file {path} is not valid: {message}")]
    Config { path: PathBuf, message: String },
    #[error("the environment variable {0} is not set")]
    MissingEnv(&'static str),
    /// An operating system call failed.
    #[error("{call} failed: {message}")]
    Os { call: &'static str, message: String },
    #[error("{0} did not respond in time")]
    Timeout(&'static str),
    /// Something only the user can deal with.
    #[error("needs_user: {0}")]
    NeedsUser(String),
    #[error("screen capture is not possible right now: {0}")]
    Capture(String),
}

impl Error {
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}
