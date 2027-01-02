//! Card Designer: the design itself, drawing and editing it, and the files
//! Net2's own Card Designer imports.

pub mod fields;
pub mod tools;

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) mod lsystem;
#[cfg(any(target_arch = "wasm32", test, verus_only))]
pub(crate) mod net2_image;

#[cfg(target_arch = "wasm32")]
pub(crate) mod art;
#[cfg(target_arch = "wasm32")]
pub(crate) mod client;
#[cfg(target_arch = "wasm32")]
pub(crate) mod corners;
#[cfg(target_arch = "wasm32")]
pub(crate) mod design;
#[cfg(target_arch = "wasm32")]
pub(crate) mod live;
#[cfg(target_arch = "wasm32")]
pub(crate) mod xml;
