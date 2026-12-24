//! Windows implementations. The only crate that contains `unsafe` code.
#![cfg(windows)]

pub mod capture;
mod clipboard;
pub mod desktop;
pub mod dpi;
pub mod hooks;
pub mod input;
mod physical;
pub mod pipe;
pub mod probe;
pub mod process;
mod security;
mod shell;
pub mod testwin;
pub mod ui;
pub mod uia;
mod vk;

use dp_core::Error;

fn os_error(call: &'static str) -> impl FnOnce(windows::core::Error) -> Error {
    move |e| Error::Os {
        call,
        message: format!("{} ({:#010x})", e.message(), e.code().0),
    }
}
