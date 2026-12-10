//! arctis: configure a SteelSeries Arctis 9 Wireless from Linux, with no vendor software.
//!
//! Talks to the transmitter's vendor HID interface. Stops on any transmitter firmware but 1.1, and can only send the
//! commands in [`protocol`]. Changes apply right away and last until the transmitter loses power, unless saved.

pub mod cli;
pub mod device;
pub mod protocol;

pub use device::Arctis;

/// What went wrong, in words for the person running the tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
