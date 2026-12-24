//! Windows implementations. The only crate that contains `unsafe` code.
#![cfg(windows)]

pub mod capture;
pub mod desktop;
pub mod dpi;
pub mod pipe;
pub mod probe;
pub mod process;
mod security;
pub mod uia;

use dp_core::Error;

fn os_error(call: &'static str) -> impl FnOnce(windows::core::Error) -> Error {
    move |e| Error::Os {
        call,
        message: format!("{} ({:#010x})", e.message(), e.code().0),
    }
}
