//! Which font the desktop uses for its windows, found the way Qt finds it: KDE's setting, GNOME's, or fontconfig's
//! sans-serif.

use std::process::Command;

pub fn desktop_font() -> (String, f32) {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if desktop.split(':').any(|d| d == "KDE") {
        return kde_font().unwrap_or_else(|| ("Noto Sans".to_owned(), 10.0));
    }
    gnome_font().unwrap_or_else(|| ("sans-serif".to_owned(), 10.0))
}

fn kde_font() -> Option<(String, f32)> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config")))?;
    let text = std::fs::read_to_string(config.join("kdeglobals")).ok()?;
    let general =
        text.split("\n[").find(|section| section.starts_with("General]") || section.starts_with("[General]"))?;
    let value = general.lines().find_map(|line| line.strip_prefix("font="))?;
    let mut parts = value.split(',');
    let family = parts.next()?.trim().to_owned();
    let size = parts.next()?.trim().parse().ok()?;
    Some((family, size))
}

fn gnome_font() -> Option<(String, f32)> {
    let out = Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "font-name"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_owned();
    let (family, size) = text.rsplit_once(' ')?;
    Some((family.trim().to_owned(), size.parse().ok()?))
}

pub struct Font {
    pub path: String,
    pub index: u32,
    pub bytes: Vec<u8>,
}

pub fn with_letters(desktop: &str, letters: &[char]) -> Result<Font, String> {
    let codes: Vec<String> = letters.iter().map(|c| format!("{:x}", u32::from(*c))).collect();
    let found = matched("%{index} %{file}", &format!("{desktop}:charset={}", codes.join(" ")))?;
    let (index, path) = found.split_once(' ').ok_or_else(|| format!("fc-match answered {found}"))?;
    Ok(Font { path: path.to_owned(), index: index.parse().unwrap_or(0), bytes: read(path)? })
}

pub fn file(pattern: &str) -> Result<Vec<u8>, String> {
    read(&matched("%{file}", pattern)?)
}

fn matched(format: &str, pattern: &str) -> Result<String, String> {
    let out = Command::new("fc-match")
        .args([&format!("--format={format}"), pattern])
        .output()
        .map_err(|e| format!("couldn't run fc-match to find the desktop's font ({e})"))?;
    let found = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() || found.is_empty() {
        return Err(format!("fc-match found no font for {pattern}"));
    }
    Ok(found)
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("couldn't read the font {path} ({e})"))
}
