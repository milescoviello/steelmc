use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Hyprland,
    Sway,
    Kde,
    X11,
}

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub app: String,
    pub title: String,
}

pub fn focused() -> Result<Window, String> {
    let desktop = desktop(|name| std::env::var(name).ok())?;
    Ok(parse_focused(desktop, &output_of(focused_command(desktop))?))
}

pub fn open_apps() -> Result<Vec<Window>, String> {
    let desktop = desktop(|name| std::env::var(name).ok())?;
    Ok(parse_open_apps(desktop, &output_of(list_command(desktop))?))
}

fn output_of((program, args): (&str, &[&str])) -> Result<String, String> {
    // kdotool usually comes from cargo install, which leaves it in ~/.cargo/bin
    let from_cargo = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cargo/bin").join(program);
    let tool = on_path(program).unwrap_or_else(from_cargo);
    let out = Command::new(tool).args(args).stderr(Stdio::null()).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("Install {program} first: it tells which window is focused.")
        } else {
            format!("{program}: {e}")
        }
    })?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

pub fn focused_command(desktop: Desktop) -> (&'static str, &'static [&'static str]) {
    match desktop {
        Desktop::Hyprland => ("hyprctl", &["activewindow", "-j"]),
        Desktop::Sway => ("swaymsg", &["-t", "get_tree"]),
        // the title first: an xdotool from before getwindowclassname still gives that much
        Desktop::Kde => ("kdotool", &["getactivewindow", "getwindowname", "getwindowclassname"]),
        Desktop::X11 => ("xdotool", &["getactivewindow", "getwindowname", "getwindowclassname"]),
    }
}

pub fn list_command(desktop: Desktop) -> (&'static str, &'static [&'static str]) {
    match desktop {
        Desktop::Hyprland => ("hyprctl", &["clients", "-j"]),
        Desktop::Sway => ("swaymsg", &["-t", "get_tree"]),
        Desktop::Kde => ("kdotool", &["search", "--name", ".", "getwindowname", "%@", "getwindowclassname", "%@"]),
        Desktop::X11 => {
            ("xdotool", &["search", "--onlyvisible", "--name", ".", "getwindowname", "%@", "getwindowclassname", "%@"])
        }
    }
}

pub fn parse_focused(desktop: Desktop, out: &str) -> Window {
    match desktop {
        Desktop::Hyprland => serde_json::from_str(out).map(|w| hyprland_window(&w)).unwrap_or_default(),
        Desktop::Sway => {
            serde_json::from_str::<Value>(out).ok().as_ref().and_then(sway_focused).map(sway_window).unwrap_or_default()
        }
        Desktop::Kde | Desktop::X11 => {
            let (title, app) = out.trim_end().split_once('\n').unwrap_or((out.trim(), ""));
            Window { app: named(app), title: named(title) }
        }
    }
}

pub fn parse_open_apps(desktop: Desktop, out: &str) -> Vec<Window> {
    let json = || serde_json::from_str::<Value>(out).unwrap_or_default();
    let mut windows: Vec<Window> = match desktop {
        Desktop::Hyprland => json().as_array().into_iter().flatten().map(hyprland_window).collect(),
        Desktop::Sway => {
            let mut found = Vec::new();
            sway_windows(&json(), &mut found);
            found
        }
        Desktop::Kde | Desktop::X11 => {
            let lines: Vec<&str> = out.lines().collect();
            let (titles, apps) = lines.split_at(lines.len() / 2);
            titles.iter().zip(apps).map(|(title, app)| Window { app: named(app), title: named(title) }).collect()
        }
    };
    let mut seen = std::collections::HashSet::new();
    windows.retain(|w| {
        !w.app.is_empty() && !DESKTOP_WINDOWS.contains(&w.app.as_str()) && seen.insert(w.app.to_lowercase())
    });
    windows
}

const DESKTOP_WINDOWS: [&str; 2] = ["plasmashell", "xwaylandvideobridge"];

/// xdotool prints (null) for a name a window doesn't have.
fn named(text: &str) -> String {
    let text = text.trim();
    if text == "(null)" { String::new() } else { text.to_owned() }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn hyprland_window(window: &Value) -> Window {
    Window { app: text(&window["class"]), title: text(&window["title"]) }
}

fn sway_window(node: &Value) -> Window {
    let app = if node["app_id"].is_string() { &node["app_id"] } else { &node["window_properties"]["class"] };
    Window { app: text(app), title: text(&node["name"]) }
}

fn sway_children(node: &Value) -> impl Iterator<Item = &Value> {
    ["nodes", "floating_nodes"].into_iter().filter_map(|key| node.get(key)?.as_array()).flatten()
}

fn sway_focused(node: &Value) -> Option<&Value> {
    if node["focused"] == true { Some(node) } else { sway_children(node).find_map(sway_focused) }
}

fn sway_windows(node: &Value, found: &mut Vec<Window>) {
    found.push(sway_window(node));
    for child in sway_children(node) {
        sway_windows(child, found);
    }
}

#[cfg(test)]
mod tests {
    use super::{Desktop, Window, desktop, parse_focused, parse_open_apps};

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

    fn window(app: &str, title: &str) -> Window {
        Window { app: app.to_owned(), title: title.to_owned() }
    }

    #[test]
    fn the_focused_window_comes_out_of_each_programs_answer() {
        let hyprland = r#"{"class": "firefox", "title": "News - Firefox"}"#;
        assert_eq!(parse_focused(Desktop::Hyprland, hyprland), window("firefox", "News - Firefox"));
        assert_eq!(parse_focused(Desktop::Hyprland, "Invalid"), Window::default(), "no window focused");
        let tree = r#"{"name": "root", "focused": false, "nodes": [{"name": "1", "focused": false, "nodes": [],
            "floating_nodes": [{"name": "BeamNG.drive", "focused": true, "app_id": null,
                                "window_properties": {"class": "steam_app_284160"}}]}]}"#;
        assert_eq!(parse_focused(Desktop::Sway, tree), window("steam_app_284160", "BeamNG.drive"));
        assert_eq!(parse_focused(Desktop::Kde, "~ : fish\nAlacritty\n"), window("Alacritty", "~ : fish"));
        assert_eq!(parse_focused(Desktop::X11, "Terminal\n"), window("", "Terminal"), "an older xdotool");
        assert_eq!(parse_focused(Desktop::X11, "(null)\n"), Window::default(), "no window focused");
    }

    #[test]
    fn open_windows_come_out_once_for_each_app() {
        let hyprland = r#"[{"class": "firefox", "title": "News"}, {"class": "", "title": ""},
            {"class": "firefox", "title": "Mail"}, {"class": "steam", "title": "Steam"}]"#;
        assert_eq!(parse_open_apps(Desktop::Hyprland, hyprland), [window("firefox", "News"), window("steam", "Steam")]);
        let tree = r#"{"name": "root", "nodes": [{"name": "1", "nodes": [
            {"name": "~", "app_id": "foot"}, {"name": "Steam", "app_id": null, "window_properties": {"class": "steam"}}]}]}"#;
        assert_eq!(parse_open_apps(Desktop::Sway, tree), [window("foot", "~"), window("steam", "Steam")]);
        let kde = "Wayland to X\nNews\n~\nxwaylandvideobridge\nfirefox\nAlacritty\n";
        assert_eq!(parse_open_apps(Desktop::Kde, kde), [window("firefox", "News"), window("Alacritty", "~")]);
        assert_eq!(parse_open_apps(Desktop::X11, ""), []);
    }
}
