//! Hosting CLAP audio plugins (`docs/QUESTIONS.md`, "CLAP audio plugins";
//! #585).
//!
//! Plugins never run inside Prism. The `prism-clap-host` program loads a
//! plugin and processes audio for it. Prism talks to it over its standard
//! input and output ([`protocol`]) through the safe [`client`], and finds
//! installed plugins with [`scan`]. A plugin that crashes or hangs ends
//! only its host process, and Prism bypasses it.
//!
//! This library has no unsafe code. Loading a plugin and calling its C
//! functions needs some, and the host program keeps all of it.

pub mod client;
pub mod protocol;
pub mod scan;

pub use client::{ClapError, HOST_PROGRAM, PluginHost, PluginInstance};
pub use protocol::{ParamInfo, PluginInfo};
