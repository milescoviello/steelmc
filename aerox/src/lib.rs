//! aerox: configure a SteelSeries Aerox 9 Wireless from Linux, with no vendor software.
//!
//! Battery, DPI, polling rate, sleep time, button bindings and lighting, over the mouse's vendor HID interface. Stops
//! on any firmware but 1.2.4 (1.5.2 on the WOW Edition, reads only), and can only send the commands in [`protocol`].
//! Changes apply right away but last until the mouse powers off, unless saved.

pub mod cli;
pub mod device;
pub mod protocol;

pub use device::Aerox;

/// What went wrong, in words for the person running the tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Something to read, not a bug: a refused command, a bad value, other firmware.
    Message(String),
    /// A command this model's firmware hasn't been checked for. It was never sent.
    NotChecked(String),
    /// The dongle is here but can't reach the mouse.
    Unreachable(String),
    /// The device went away mid-conversation.
    Lost(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Message(m) | Error::NotChecked(m) | Error::Unreachable(m) => f.write_str(m),
            Error::Lost(e) => write!(f, "lost the device, was it unplugged? ({e})"),
        }
    }
}

impl std::error::Error for Error {}
