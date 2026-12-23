//! Headless Node daemon client for Meru's Svelte design surface engine.
//!
//! Provides Node binary and engine directory resolution ([`node`]), typed
//! JSON-RPC and bridge protocol messages ([`protocol`]), and the process-group
//! managed daemon client ([`client::DesignClient`]).

pub mod client;
pub mod node;
pub mod protocol;

pub use client::DesignClient;
pub use node::{resolve_engine_dir, resolve_node};
pub use protocol::*;
