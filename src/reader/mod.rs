//! The Paxton USB desktop reader: its protocol, the cards it reads, and the
//! browser connection to it.

#[cfg(target_arch = "wasm32")]
mod client;
pub mod protocol;
pub mod token;

#[cfg(target_arch = "wasm32")]
pub(crate) use client::*;
