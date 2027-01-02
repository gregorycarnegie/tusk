pub mod batch;
pub mod card_fields;
pub mod card_tools;
pub mod manage;
pub mod net2;
pub mod people;
pub mod protocol;
pub mod queue;
pub mod sheet;
pub mod token;
pub mod tsql;

#[cfg(any(target_arch = "wasm32", test))]
mod lsystem;
#[cfg(any(target_arch = "wasm32", test, verus_only))]
mod net2_image;

#[cfg(target_arch = "wasm32")]
mod batch_client;
#[cfg(target_arch = "wasm32")]
mod card_art;
#[cfg(target_arch = "wasm32")]
mod card_corners;
#[cfg(target_arch = "wasm32")]
mod card_design;
#[cfg(target_arch = "wasm32")]
mod card_xml;
#[cfg(target_arch = "wasm32")]
mod client;
#[cfg(target_arch = "wasm32")]
mod designer_client;
#[cfg(target_arch = "wasm32")]
mod designer_live;
#[cfg(target_arch = "wasm32")]
mod manage_client;
#[cfg(target_arch = "wasm32")]
mod manage_site_client;
#[cfg(target_arch = "wasm32")]
mod net2_client;
#[cfg(target_arch = "wasm32")]
mod people_client;
#[cfg(target_arch = "wasm32")]
mod portrait_client;
#[cfg(target_arch = "wasm32")]
mod reader;
