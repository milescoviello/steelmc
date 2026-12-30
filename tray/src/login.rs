use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

pub struct AtLogin {
    pub file: &'static str,
    pub name: &'static str,
    pub comment: &'static str,
    pub arguments: &'static str,
}

pub fn entry_path(what: &AtLogin) -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"), PathBuf::from);
    config.join("autostart").join(format!("{}.desktop", what.file))
}

pub fn turn_on(what: &AtLogin, entry: &Path, program: &Path) -> Result<()> {
    let text = format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment={}\nExec={}{}\nIcon=input-mouse\nTerminal=false\n",
        what.name,
        what.comment,
        program.display(),
        what.arguments
    );
    entry.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::write(entry, text)
}

pub fn turn_off(entry: &Path) -> Result<()> {
    std::fs::remove_file(entry).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) })
}
