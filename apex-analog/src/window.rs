//! The focused window's title, from each desktop that tells other programs: Hyprland, Sway, KDE, and X11 sessions.
//! GNOME on Wayland doesn't.

use serde_json::Value;

/// How the focused window is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Hyprland,
    Sway,
    Kde,
    X11,
}

/// Which desktop this session runs, from its environment (`var` reads a variable), or why it can't be asked.
pub fn desktop(var: impl Fn(&str) -> Option<String>) -> Result<Desktop, String> {
    let set = |name: &str| var(name).is_some_and(|v| !v.is_empty());
    if set("HYPRLAND_INSTANCE_SIGNATURE") {
        return Ok(Desktop::Hyprland);
    }
    if set("SWAYSOCK") {
        return Ok(Desktop::Sway);
    }
    let current = var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase();
    if current.split(':').any(|d| d == "KDE") {
        return Ok(Desktop::Kde);
    }
    let wayland = set("WAYLAND_DISPLAY") || var("XDG_SESSION_TYPE").as_deref() == Some("wayland");
    if !wayland && set("DISPLAY") {
        return Ok(Desktop::X11);
    }
    Err(if current.contains("GNOME") {
        "GNOME on Wayland doesn't tell other programs which window is focused.".to_owned()
    } else {
        "This desktop doesn't say which window is focused: KDE, Hyprland, Sway and X11 sessions do.".to_owned()
    })
}

/// The program that asks it, and its arguments.
pub fn command(desktop: Desktop) -> (&'static str, &'static [&'static str]) {
    match desktop {
        Desktop::Hyprland => ("hyprctl", &["activewindow", "-j"]),
        Desktop::Sway => ("swaymsg", &["-t", "get_tree"]),
        Desktop::Kde => ("kdotool", &["getactivewindow", "getwindowname"]),
        Desktop::X11 => ("xdotool", &["getactivewindow", "getwindowname"]),
    }
}

/// The title in what that program printed; empty when no window is focused.
pub fn title(desktop: Desktop, out: &str) -> String {
    let json = || serde_json::from_str::<Value>(out).ok();
    match desktop {
        Desktop::Hyprland => json().and_then(|w| w.get("title")?.as_str().map(str::to_owned)),
        Desktop::Sway => json().as_ref().and_then(focused),
        Desktop::Kde | Desktop::X11 => Some(out.trim().to_owned()),
    }
    .unwrap_or_default()
}

/// The focused window's name in Sway's tree.
fn focused(node: &Value) -> Option<String> {
    if node.get("focused").and_then(Value::as_bool) == Some(true) {
        return node.get("name").and_then(Value::as_str).map(str::to_owned);
    }
    ["nodes", "floating_nodes"].iter().filter_map(|key| node.get(key)?.as_array()).flatten().find_map(focused)
}

#[cfg(test)]
mod tests {
    use super::{Desktop, desktop, title};

    fn session(vars: &[(&str, &str)]) -> Result<Desktop, String> {
        desktop(|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned()))
    }

    #[test]
    fn each_desktop_is_known_by_its_environment() {
        let hyprland = [("HYPRLAND_INSTANCE_SIGNATURE", "abc"), ("WAYLAND_DISPLAY", "wayland-1")];
        assert_eq!(session(&hyprland), Ok(Desktop::Hyprland));
        assert_eq!(session(&[("SWAYSOCK", "/run/user/1000/sway.sock")]), Ok(Desktop::Sway));
        assert_eq!(session(&[("XDG_CURRENT_DESKTOP", "KDE"), ("WAYLAND_DISPLAY", "wayland-0")]), Ok(Desktop::Kde));
        assert_eq!(session(&[("XDG_CURRENT_DESKTOP", "XFCE"), ("DISPLAY", ":0")]), Ok(Desktop::X11));
        let gnome = [("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"), ("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")];
        assert_eq!(
            session(&gnome),
            Err("GNOME on Wayland doesn't tell other programs which window is focused.".into())
        );
    }

    #[test]
    fn titles_come_out_of_each_programs_answer() {
        assert_eq!(title(Desktop::Hyprland, r#"{"class": "firefox", "title": "News - Firefox"}"#), "News - Firefox");
        assert_eq!(title(Desktop::Hyprland, "Invalid"), "", "no window focused");
        let tree = r#"{"name": "root", "focused": false, "nodes": [{"name": "1", "focused": false, "nodes": [],
            "floating_nodes": [{"name": "BeamNG.drive", "focused": true}]}]}"#;
        assert_eq!(title(Desktop::Sway, tree), "BeamNG.drive");
        assert_eq!(title(Desktop::X11, "Terminal\n"), "Terminal");
    }
}
