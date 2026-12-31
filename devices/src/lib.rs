pub mod check;
pub mod cli;
pub mod definitions;
pub mod encode;
pub mod gear;
pub mod keep;
pub mod polling;
pub mod scan;
pub mod table;

use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(String),
    Message(String),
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

#[derive(Clone, Debug)]
pub struct System {
    pub usb: PathBuf,
    pub hidraw: PathBuf,
    pub os_release: PathBuf,
    pub kernel: String,
    pub remembered: PathBuf,
}

impl System {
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
