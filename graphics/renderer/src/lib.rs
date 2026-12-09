#![deny(unsafe_op_in_unsafe_fn)]
//! Experimental private-context renderer. Do not attach to a game context yet.
#[cfg(windows)]
mod dx11;
pub mod mesh;
#[cfg(windows)]
pub use dx11::{run_overlay_self_test, OverlayRenderer};
#[cfg(windows)]
pub use dx11::{PreviewSurface, RenderError};
