#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Buttons,
    Equalizer,
    Keys,
    Sensitivity,
    Lighting,
    Settings,
}

const BESIDE: [Section; 3] = [Section::Sensitivity, Section::Lighting, Section::Settings];
const MAIN: [Section; 3] = [Section::Buttons, Section::Equalizer, Section::Keys];
const LIGHTS: [&str; 7] = ["color", "light", "led", "brightness", "rainbow", "effect", "dim_timer"];
const SENSOR: [&str; 3] = ["sensitivity", "polling_rate", "lift_off"];

impl Section {
    pub fn of(name: &str, kind: &str) -> Section {
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        match kind {
            "buttons" => Section::Buttons,
            "eq" => Section::Equalizer,
            "per_key" => Section::Keys,
            _ if name.starts_with("eq_") => Section::Equalizer,
            _ if name.starts_with("screen") => Section::Settings,
            _ if has(&["rapid", "actuation"]) => Section::Keys,
            _ if has(&SENSOR) => Section::Sensitivity,
            _ if has(&LIGHTS) => Section::Lighting,
            _ => Section::Settings,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Section::Buttons => "Buttons",
            Section::Equalizer => "Equalizer",
            Section::Keys => "Keys",
            Section::Sensitivity => "Sensitivity",
            Section::Lighting => "Lighting",
            Section::Settings => "Settings",
        }
    }
}

pub fn columns(there: impl Fn(Section) -> bool) -> [Vec<Section>; 2] {
    let of = |sections: [Section; 3]| sections.into_iter().filter(|s| there(*s)).collect::<Vec<_>>();
    let (mut main, mut beside) = (of(MAIN), of(BESIDE));
    if main.is_empty() && !beside.is_empty() {
        main.push(beside.remove(0));
    }
    [main, beside]
}

#[cfg(test)]
mod tests {
    use super::{Section, columns};

    #[test]
    fn settings_go_where_they_are_looked_for() {
        for (name, kind, section) in [
            ("buttons_mapping", "buttons", Section::Buttons),
            ("sensitivity1", "number", Section::Sensitivity),
            ("polling_rate", "choice", Section::Sensitivity),
            ("z2_color", "gradient", Section::Lighting),
            ("led_brightness", "number", Section::Lighting),
            ("screen_brightness", "number", Section::Settings),
            ("eq_preset", "choice", Section::Equalizer),
            ("sleep_timer", "number", Section::Settings),
            ("rapid_tap", "choice", Section::Keys),
        ] {
            assert_eq!(Section::of(name, kind), section, "{name}");
        }
    }

    #[test]
    fn neither_column_is_left_empty() {
        let only = |there: &'static [Section]| columns(move |s| there.contains(&s));
        assert_eq!(only(&[Section::Lighting, Section::Settings]), [vec![Section::Lighting], vec![Section::Settings]]);
        assert_eq!(only(&[Section::Buttons, Section::Lighting]), [vec![Section::Buttons], vec![Section::Lighting]]);
        assert_eq!(only(&[Section::Settings]), [vec![Section::Settings], vec![]]);
    }
}
