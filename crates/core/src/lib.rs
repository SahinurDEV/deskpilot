//! Shared types, OS traits, configuration and the daemon protocol.
#![forbid(unsafe_code)]

pub mod config;
pub mod connect;
pub mod error;
pub mod geometry;
pub mod keys;
pub mod platform;
pub mod product;
pub mod protocol;
pub mod tools;

pub use error::{Error, Result};
