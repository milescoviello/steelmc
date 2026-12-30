use super::input::at;
use steelmc_common::Json;
use steelmc_devices::encode::{gradient_stops, parse_color, py_float};

pub const AS_USUAL: &str = "default";
const BLACK: &str = "000000";
const OFF: [&str; 3] = ["off", "none", "disable"];
const MEDIA: [(&str, &str); 7] = [
    ("playpause", "Play or pause"),
    ("next", "Next track"),
    ("previous", "Previous track"),
    ("stop", "Stop"),
    ("mute", "Mute"),
    ("volumeup", "Volume up"),
    ("volumedown", "Volume down"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Field,
    Color,
    ColorOrOff,
    Zones(usize),
    Stages { most: usize, min: i64, max: i64, step: i64 },
    Buttons { buttons: Vec<MouseButton>, does: Vec<(String, String)>, types_keys: bool },
    Bands { names: Vec<String>, presets: Vec<(String, Vec<i64>)>, lowest: i64, highest: i64, step: i64 },
    Gradient { most: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MouseButton {
    pub name: String,
    pub label: String,
    pub usually: String,
}

fn whole(json: &Json) -> i64 {
    json.as_i64().unwrap_or(0)
}

fn count(json: &Json) -> usize {
    usize::try_from(whole(json)).unwrap_or(0)
}

fn tenths(db: &Json) -> i64 {
    (db.as_f64().unwrap_or(0.0) * 10.0).round() as i64
}

fn number_after(name: &str, word: &str) -> Option<u32> {
    name.strip_prefix(word)?.parse().ok()
}

fn button_label(name: &str) -> String {
    match name {
        "button1" => "Left".to_owned(),
        "button2" => "Right".to_owned(),
        "button3" => "Wheel click".to_owned(),
        _ => does_label(name),
    }
}

fn does_label(action: &str) -> String {
    let named = [
        ("button1", "Left click"),
        ("button2", "Right click"),
        ("button3", "Wheel click"),
        ("scrollup", "Scroll up"),
        ("scrolldown", "Scroll down"),
        ("tiltleft", "Tilt left"),
        ("tiltright", "Tilt right"),
        ("dpi", "Next DPI"),
        ("disable", "Nothing"),
        ("disabled", "Nothing"),
    ];
    let known = named.iter().chain(&MEDIA).find(|(name, _)| *name == action).map(|(_, label)| (*label).to_owned());
    known.or_else(|| Some(format!("Button {}", number_after(action, "button")?))).unwrap_or_else(|| action.to_owned())
}

fn in_order(name: &str) -> (bool, u32) {
    let second = u32::from(name.ends_with("down") || name.ends_with("right"));
    number_after(name, "button").map_or((true, second), |number| (false, number))
}

fn buttons_of(spec: &Json) -> Control {
    let mut buttons: Vec<MouseButton> = at(spec, "buttons")
        .as_obj()
        .unwrap_or_default()
        .iter()
        .map(|(name, data)| {
            let (name, usually) = (name.to_lowercase(), at(data, "default").py_str().to_lowercase());
            MouseButton { label: button_label(&name), usually: does_label(&usually), name }
        })
        .collect();
    buttons.sort_by_key(|b| in_order(&b.name));
    let special = at(spec, "special").as_obj().unwrap_or_default().iter();
    let special = special.filter(|(_, code)| code.as_i64().is_some()).map(|(name, _)| name.as_str());
    let media = MEDIA.iter().map(|(name, _)| *name).filter(|_| *at(spec, "media") != Json::Null);
    let mut does: Vec<(String, String)> = Vec::new();
    for action in special.chain(buttons.iter().map(|b| b.name.as_str())).chain(media) {
        if !does.iter().any(|(_, known)| known == action) {
            does.push((does_label(action), action.to_owned()));
        }
    }
    Control::Buttons { buttons, does, types_keys: *at(spec, "keyboard") != Json::Null }
}

fn band_names(spec: &Json) -> Vec<String> {
    let hz: Vec<i64> = at(spec, "hz").as_list().unwrap_or_default().iter().map(whole).collect();
    let bands = count(at(spec, "bands"));
    if hz.len() != bands {
        return (1..=bands).map(|n| n.to_string()).collect();
    }
    hz.iter().map(|&hz| if hz >= 1000 { format!("{}K", hz / 1000) } else { hz.to_string() }).collect()
}

impl Control {
    pub fn of(spec: &Json) -> Control {
        match at(spec, "type").py_str().as_str() {
            "color" | "color_split" => Control::Color,
            "reactive_color" => Control::ColorOrOff,
            "zones" => Control::Zones(count(at(spec, "zones"))),
            "dpi_stages" => {
                let range: Vec<i64> = at(spec, "input").as_list().unwrap_or_default().iter().map(whole).collect();
                let [min, max, step] = range[..] else { return Control::Field };
                Control::Stages { most: count(at(spec, "max_stages")), min, max, step }
            }
            "buttons" => buttons_of(spec),
            "eq" => {
                let gains = |list: &Json| list.as_list().unwrap_or_default().iter().map(tenths).collect();
                let presets = at(spec, "presets").as_obj().unwrap_or_default();
                Control::Bands {
                    names: band_names(spec),
                    presets: presets.iter().map(|(name, list)| (name.clone(), gains(list))).collect(),
                    lowest: tenths(at(spec, "min")),
                    highest: tenths(at(spec, "max")),
                    step: 10 / whole(at(spec, "per_db")).max(1),
                }
            }
            "gradient" => Control::Gradient { most: 14 },
            "gradient2" => Control::Gradient { most: count(at(at(spec, "header"), "max_colors")) },
            _ => Control::Field,
        }
    }

    /// The device isn't asked what it's set to, so a control starts where the definition says it does out of the box.
    pub fn starts_with(&self, spec: &Json) -> String {
        match self {
            Control::Stages { .. } | Control::Buttons { .. } | Control::Gradient { .. } => at(spec, "default").py_str(),
            Control::Bands { names, presets, .. } if presets.is_empty() => vec!["0"; names.len()].join(","),
            _ => String::new(),
        }
    }

    pub fn is_tall(&self) -> bool {
        !matches!(self, Control::Field | Control::Color | Control::ColorOrOff)
    }
}

pub fn color(text: &str) -> Option<String> {
    let [r, g, b] = parse_color(Some(text)).ok()?;
    Some(format!("{r:02x}{g:02x}{b:02x}"))
}

pub fn is_off(text: &str) -> bool {
    OFF.contains(&text.trim().to_lowercase().as_str())
}

pub fn zones(text: &str, count: usize) -> Option<Vec<String>> {
    let parts: Vec<&str> = text.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    match parts[..] {
        [] => Some(vec![BLACK.to_owned(); count]),
        [one] => Some(vec![color(one)?; count]),
        _ if parts.len() == count => parts.into_iter().map(color).collect(),
        _ => None,
    }
}

pub fn zones_text(zones: &[String]) -> String {
    match zones {
        [first, rest @ ..] if rest.iter().all(|zone| zone == first) => first.clone(),
        _ => zones.join(","),
    }
}

pub fn stages(text: &str, most: usize) -> Option<Vec<i64>> {
    let dpis: Option<Vec<i64>> =
        text.split(',').map(str::trim).filter(|d| !d.is_empty()).map(|d| d.parse().ok()).collect();
    dpis.filter(|dpis| (1..=most).contains(&dpis.len()))
}

pub fn stages_text(dpis: &[i64]) -> String {
    dpis.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

pub fn actions(text: &str, buttons: &[MouseButton]) -> Option<Vec<String>> {
    let mut actions = vec![AS_USUAL.to_owned(); buttons.len()];
    if text.trim().is_empty() || text.trim().eq_ignore_ascii_case(AS_USUAL) {
        return Some(actions);
    }
    for part in text.split(',') {
        let (name, action) = part.split_once('=')?;
        let index = buttons.iter().position(|b| b.name == name.trim().to_lowercase())?;
        action.trim().clone_into(&mut actions[index]);
    }
    Some(actions)
}

pub fn actions_text(actions: &[String], buttons: &[MouseButton]) -> String {
    let changed = buttons.iter().zip(actions).filter(|(_, action)| *action != AS_USUAL);
    let changed: Vec<String> = changed.map(|(button, action)| format!("{}={action}", button.name)).collect();
    if changed.is_empty() { AS_USUAL.to_owned() } else { changed.join(",") }
}

pub fn gains(text: &str, presets: &[(String, Vec<i64>)], bands: usize) -> Option<Vec<i64>> {
    let typed = text.trim().to_lowercase();
    if let Some((_, gains)) = presets.iter().find(|(name, _)| *name == typed) {
        return Some(gains.clone());
    }
    let gains: Option<Vec<i64>> = typed
        .split(',')
        .filter(|g| !g.trim().is_empty())
        .map(|g| py_float(g).map(|db| (db * 10.0).round() as i64))
        .collect();
    gains.filter(|gains| gains.len() == bands)
}

pub fn gains_text(gains: &[i64]) -> String {
    let db = |tenths: &i64| {
        if tenths % 10 == 0 { (tenths / 10).to_string() } else { format!("{:.1}", *tenths as f64 / 10.0) }
    };
    gains.iter().map(db).collect::<Vec<_>>().join(",")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub ms: i64,
    pub stops: Vec<(i64, String)>,
}

pub fn gradient(text: &str) -> Option<Gradient> {
    let (ms, stops) = gradient_stops(text).ok()?;
    let stops = stops.iter().map(|(at, [r, g, b])| (*at, format!("{r:02x}{g:02x}{b:02x}"))).collect();
    Some(Gradient { ms: i64::try_from(ms).ok()?, stops })
}

pub fn gradient_text(gradient: &Gradient) -> String {
    let stops: Vec<String> = gradient.stops.iter().map(|(at, color)| format!("{color}@{at}")).collect();
    format!("{}ms:{}", gradient.ms, stops.join(","))
}
