pub mod batch;
pub mod designer;
pub mod manage;
pub mod net2;
pub mod people;
pub mod reader;
pub mod sheet;

#[cfg(target_arch = "wasm32")]
mod client;
