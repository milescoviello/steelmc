//! How actions and settings read on screen.

pub const MEDIA_LABELS: [(&str, &str); 7] = [
    ("play-pause", "Play or pause"),
    ("next", "Next track"),
    ("previous", "Previous track"),
    ("stop", "Stop"),
    ("mute", "Mute"),
    ("volume-up", "Volume up"),
    ("volume-down", "Volume down"),
];

/// Python's `str.capitalize`: the first letter upper case, the rest lower.
pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect())
}

fn media_label(name: &str) -> String {
    MEDIA_LABELS.iter().find(|(n, _)| *n == name).map_or_else(|| name.to_owned(), |(_, label)| (*label).to_owned())
}

/// `alt+tab` -> `Alt+Tab`, `mouse6` -> `Button 6`, for showing on a keycap.
pub fn pretty_action(action: &str) -> String {
    let part = |p: &str| if p.chars().count() == 1 { p.to_uppercase() } else { capitalize(p) };
    match action {
        "none" => "Nothing".to_owned(),
        "dpi" => "Next DPI".to_owned(),
        "scroll-up" | "scroll-down" | "tilt-left" | "tilt-right" => capitalize(&action.replace('-', " ")),
        _ if action.starts_with("mouse") => format!("Button {}", &action[5..]),
        _ if action.starts_with("media:") => media_label(&action[6..]),
        _ if !action.contains('+') => format!("Key {}", part(action)),
        _ => action.split('+').map(part).collect::<Vec<_>>().join("+"),
    }
}

/// A timer in the words of the mouse's menus: Off, 30 s, 5 min.
pub fn timer_label(ms: i64) -> String {
    aerox::cli::format_timer(ms.clamp(0, i64::from(u32::MAX)) as u32).replace("off", "Off")
}

/// "s" after a count other than one.
pub fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}
