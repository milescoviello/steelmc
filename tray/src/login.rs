use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

pub fn entry_path() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"), PathBuf::from);
    config.join("autostart/steelmc-tray.desktop")
}

pub fn turn_on(entry: &Path, program: &Path) -> Result<()> {
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=SteelMC tray\nComment=Battery of SteelSeries wireless devices\n\
         Exec={}\nIcon=input-mouse\nTerminal=false\n",
        program.display()
    );
    entry.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::write(entry, text)
}

pub fn turn_off(entry: &Path) -> Result<()> {
    std::fs::remove_file(entry).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) })
}
