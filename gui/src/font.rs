//! Which font the desktop uses for its windows, found the way Qt finds it: KDE's setting, GNOME's, or fontconfig's
//! sans-serif.

use std::process::Command;

/// The family and size in points: KDE's `font` (Noto Sans 10 unless changed), GNOME's `font-name`, or sans-serif 10.
pub fn desktop_font() -> (String, f32) {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if desktop.split(':').any(|d| d == "KDE") {
        return kde_font().unwrap_or_else(|| ("Noto Sans".to_owned(), 10.0));
    }
    gnome_font().unwrap_or_else(|| ("sans-serif".to_owned(), 10.0))
}

/// `font=Noto Sans,10,-1,5,...` under `[General]` in kdeglobals.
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

/// `'Adwaita Sans 11'` from gsettings.
fn gnome_font() -> Option<(String, f32)> {
    let out = Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "font-name"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_owned();
    let (family, size) = text.rsplit_once(' ')?;
    Some((family.trim().to_owned(), size.parse().ok()?))
}

/// The file fontconfig picks for a pattern like `Noto Sans:weight=demibold`.
pub fn file(pattern: &str) -> Result<Vec<u8>, String> {
    let out = Command::new("fc-match")
        .args(["--format=%{file}", pattern])
        .output()
        .map_err(|e| format!("couldn't run fc-match to find the desktop's font ({e})"))?;
    let path = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() || path.is_empty() {
        return Err(format!("fc-match found no font for {pattern}"));
    }
    std::fs::read(&path).map_err(|e| format!("couldn't read the font {path} ({e})"))
}
