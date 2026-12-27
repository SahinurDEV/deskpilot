//! The resident process and the client used to reach it.
#![forbid(unsafe_code)]

pub mod client;
mod remote_switch;
mod runner;
pub mod safety;
pub mod server;
