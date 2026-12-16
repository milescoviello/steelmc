//! apex-oled: drive the 128x40 OLED on a SteelSeries Apex Pro Gen 3, straight through its hidraw node, or through
//! the apex-oledd daemon when it's running.

pub mod cli;
pub mod client;
pub mod daemon;
pub mod http;
pub mod panel;
pub mod picture;
pub mod process;
pub mod text;
pub mod unicode;
