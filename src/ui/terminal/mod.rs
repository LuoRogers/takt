//! Terminal emulation surface: view, codec, renderer and search.

pub mod codec;
pub mod render;
pub mod search;
pub mod view;

pub use view::{TerminalRenderOpts, TerminalView};
