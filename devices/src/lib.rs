//! steelmc-devices: which SteelSeries devices are plugged in, which tool here works with each, and settings for the
//! ones a definition in `families/` covers.
//!
//! Listing, probing and reporting only read what Linux shows in /sys. `show`, `set` and `save` talk to a device, using
//! only the commands its definition lists, and only after every value has been checked.

pub mod check;
pub mod cli;
pub mod definitions;
pub mod encode;
pub mod gear;
pub mod scan;
pub mod table;

use std::path::PathBuf;

/// steelmc's version, which device reports carry.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What went wrong, in words for the person running the tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A value that doesn't fit the setting. Nothing was sent.
    Refused(String),
    /// Anything else to say: not covered, not plugged in, no permission, no answer.
    Message(String),
    /// The device went away mid-conversation.
    Lost(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Refused(m) | Error::Message(m) => f.write_str(m),
            Error::Lost(e) => write!(f, "lost the device, was it unplugged? ({e})"),
        }
    }
}

impl std::error::Error for Error {}

/// Where this computer keeps what the tool reads and writes. Tests point these into a made-up tree.
#[derive(Clone, Debug)]
pub struct System {
    /// USB devices, normally /sys/bus/usb/devices.
    pub usb: PathBuf,
    /// hidraw nodes, normally /sys/class/hidraw.
    pub hidraw: PathBuf,
    /// The distro's name, normally /etc/os-release.
    pub os_release: PathBuf,
    /// The running kernel's release, as `uname -r` prints it.
    pub kernel: String,
    /// The settings last set here, normally ~/.config/steelmc/devices.json.
    pub remembered: PathBuf,
}

impl System {
    /// This computer.
    pub fn here() -> System {
        let config = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map_or_else(
            || PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into())).join(".config"),
            PathBuf::from,
        );
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_else(|_| "unknown".to_owned());
        System {
            usb: "/sys/bus/usb/devices".into(),
            hidraw: steelmc_hid::SYSFS_HIDRAW.into(),
            os_release: "/etc/os-release".into(),
            kernel: kernel.trim().to_owned(),
            remembered: config.join("steelmc/devices.json"),
        }
    }
}
