//! Framework-agnostic chat layer for the pi coding agent (<https://pi.dev>).
//!
//! - [`chat::PiChat`]: start pi, send prompts, read the live transcript. Start here.
//! - [`session::ChatSession`]: the I/O-free state machine behind it, for hosts with their own runtime.
//! - [`settings::PiChatSettings`]: every user setting, serde-ready.
//! - [`store`]: pi's files — saved sessions, `models.json` providers, `auth.json` credential
//!   kinds, `mcp.json` servers.
//! - [`modes`] and [`extensions`]: access modes, Plan/Build/Ask workflows and auto titles,
//!   implemented by pi extensions bundled in this crate.
//! - [`client::PiProcess`]: the raw JSONL RPC client.
//!
//! Dependencies: `serde` and `serde_json` only. No async runtime, no GUI.

pub mod attachments;
pub mod chat;
pub mod client;
pub mod extensions;
pub mod launch;
pub mod modes;
pub mod protocol;
pub mod session;
pub mod settings;
pub mod store;

use std::fmt;

pub use chat::{ChatUpdate, PiChat, StartOptions};
pub use client::RecordObserver;
pub use settings::PiChatSettings;

#[derive(Debug, Clone, PartialEq)]
pub struct Error(String);

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// `anyhow`-style context for the crate's own errors.
pub(crate) trait Context<T> {
    fn context(self, message: impl fmt::Display) -> Result<T>;
    fn with_context<M: fmt::Display>(self, message: impl FnOnce() -> M) -> Result<T>;
}

impl<T, E: fmt::Display> Context<T> for std::result::Result<T, E> {
    fn context(self, message: impl fmt::Display) -> Result<T> {
        self.map_err(|error| Error(format!("{message}: {error}")))
    }

    fn with_context<M: fmt::Display>(self, message: impl FnOnce() -> M) -> Result<T> {
        self.map_err(|error| Error(format!("{}: {error}", message())))
    }
}

impl<T> Context<T> for Option<T> {
    fn context(self, message: impl fmt::Display) -> Result<T> {
        self.ok_or_else(|| Error(message.to_string()))
    }

    fn with_context<M: fmt::Display>(self, message: impl FnOnce() -> M) -> Result<T> {
        self.ok_or_else(|| Error(message().to_string()))
    }
}

macro_rules! ensure {
    ($condition:expr, $($message:tt)+) => {
        if !$condition {
            return Err($crate::Error::new(format!($($message)+)));
        }
    };
}

macro_rules! bail {
    ($($message:tt)+) => {
        return Err($crate::Error::new(format!($($message)+)))
    };
}

pub(crate) use {bail, ensure};
