use super::values::{self, AS_USUAL, Control, Gradient, MouseButton};
use crate::widgets::bands::bands;
use crate::widgets::button::Button;
use crate::widgets::check::checkbox;
use crate::widgets::choice::{Choice, combo};
use crate::widgets::edit::line_edit;
use crate::widgets::number::{Spin, spin_int};
use crate::widgets::panel::{cell, line, muted, widest};
use crate::widgets::swatch::swatch;
use eframe::egui::{Rect, Ui, vec2};

const FIRST_COLOR: &str = "ffffff";
const A_KEY: &str = "a key";
const BANDS_HEIGHT: f32 = 190.0;
const SHOWN_DPI: Spin = Spin { min: 0.0, max: 0.0, step: 1.0, decimals: 0, suffix: " DPI" };
const DURATION: Spin = Spin { min: 100.0, max: 30000.0, step: 100.0, decimals: 0, suffix: " ms" };
const POSITION: Spin = Spin { min: 0.0, max: 100.0, step: 1.0, decimals: 0, suffix: " %" };

type Understood = bool;

/// What's typed or was last set can be something a control has no way to show; then it's left as text.
pub fn show(ui: &mut Ui, control: &Control, text: &mut String, placeholder: &str) -> Understood {
    let width = ui.available_width();
    match control {
        Control::Field => return false,
        Control::Color => color(ui, text, placeholder),
        Control::ColorOrOff => color_or_off(ui, text, placeholder),
        Control::Zones(count) => return zones(ui, text, *count),
        Control::Stages { most, min, max, step } => {
            let dpi = Spin { min: *min as f64, max: *max as f64, step: *step as f64, ..SHOWN_DPI };
            return stages(ui, text, *most, &dpi);
        }
        Control::Buttons { buttons, does, types_keys } => return mouse_buttons(ui, text, buttons, does, *types_keys),
        Control::Bands { names, presets, lowest, highest, step } => {
            let Some(mut gains) = values::gains(text, presets, names.len()) else { return false };
            preset_row(ui, text, presets, &gains);
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let area = Rect::from_min_size(ui.cursor().min, vec2(width, BANDS_HEIGHT));
            let before = gains.clone();
            bands(ui, area, &mut gains, &names, &(*lowest..=*highest));
            if gains != before {
                let on_a_step: Vec<i64> =
                    gains.iter().map(|g| (*g as f64 / *step as f64).round() as i64 * step).collect();
                *text = values::gains_text(&on_a_step);
            }
        }
        Control::Gradient { most } => return gradient(ui, text, *most),
    }
    true
}

fn color(ui: &mut Ui, text: &mut String, placeholder: &str) {
    let shown = values::color(text).unwrap_or_default();
    if let Some(picked) = swatch(ui, &shown, "Pick a colour") {
        *text = picked;
    }
    let width = ui.available_width();
    line_edit(ui, text, placeholder, Some(width));
}

fn color_or_off(ui: &mut Ui, text: &mut String, placeholder: &str) {
    let mut on = !values::is_off(text);
    if checkbox(ui, &mut on, "On") {
        if on { FIRST_COLOR } else { "off" }.clone_into(text);
    }
    if on {
        color(ui, text, placeholder);
    }
}

fn zones(ui: &mut Ui, text: &mut String, count: usize) -> Understood {
    let Some(mut zones) = values::zones(text, count) else { return false };
    line(ui, 30.0, |ui| {
        let mut changed = false;
        for (i, zone) in zones.iter_mut().enumerate() {
            if let Some(picked) = swatch(ui, zone, &format!("Zone {}", i + 1)) {
                *zone = picked;
                changed = true;
            }
        }
        if changed {
            *text = values::zones_text(&zones);
        }
        if Button::new("All like the first").show(ui).clicked() {
            text.clone_from(&zones[0]);
        }
    });
    true
}

fn stages(ui: &mut Ui, text: &mut String, most: usize, dpi: &Spin) -> Understood {
    let Some(mut dpis) = values::stages(text, most) else { return false };
    let mut changed = false;
    let mut steps = Choice::new((1..=most).map(|n| (format!("{n} step{}", crate::text::plural(n)), n)));
    steps.pick(&dpis.len());
    line(ui, 31.0, |ui| {
        muted(ui, "Cycle through");
        if combo(ui, &mut steps, true, None) {
            let last = dpis.last().copied().unwrap_or(800);
            dpis.resize(steps.value().copied().unwrap_or(1), last);
            changed = true;
        }
    });
    let column = widest(ui, &["Step 5"]) + 12.0;
    for (i, value) in dpis.iter_mut().enumerate() {
        line(ui, 34.0, |ui| {
            cell(ui, column, |ui| muted(ui, &format!("Step {}", i + 1)));
            let width = ui.available_width();
            changed |= spin_int(ui, value, dpi, Some(width));
        });
    }
    if changed {
        *text = values::stages_text(&dpis);
    }
    true
}

fn mouse_buttons(
    ui: &mut Ui,
    text: &mut String,
    buttons: &[MouseButton],
    does: &[(String, String)],
    types_keys: bool,
) -> Understood {
    let Some(mut actions) = values::actions(text, buttons) else { return false };
    let labels: Vec<&str> = buttons.iter().map(|b| b.label.as_str()).collect();
    let column = widest(ui, &labels) + 12.0;
    let mut changed = false;
    for (button, action) in buttons.iter().zip(&mut actions) {
        line(ui, 32.0, |ui| {
            cell(ui, column, |ui| muted(ui, &button.label));
            changed |= what_it_does(ui, button, action, does, types_keys);
        });
    }
    if changed {
        *text = values::actions_text(&actions, buttons);
    }
    true
}

fn what_it_does(
    ui: &mut Ui,
    button: &MouseButton,
    action: &mut String,
    does: &[(String, String)],
    types_keys: bool,
) -> bool {
    let usual = (format!("As usual ({})", button.usually), AS_USUAL.to_owned());
    let key = types_keys.then(|| ("A key".to_owned(), A_KEY.to_owned()));
    let mut choice = Choice::new(std::iter::once(usual).chain(key).chain(does.iter().cloned()));
    let is_a_key = choice.find(action).is_none();
    choice.pick(&if is_a_key { A_KEY.to_owned() } else { action.clone() });
    let whole = ui.available_width();
    let mut changed = false;
    if combo(ui, &mut choice, true, Some(if is_a_key { 96.0 } else { whole })) {
        *action = choice.value().filter(|picked| *picked != A_KEY).cloned().unwrap_or_default();
        changed = true;
    }
    if is_a_key {
        let width = ui.available_width();
        let mut key = action.clone();
        line_edit(ui, &mut key, "a, f13, enter", Some(width));
        let key = key.replace(',', "comma").replace('=', "equal");
        changed |= key != *action;
        *action = key;
    }
    changed
}

fn preset_row(ui: &mut Ui, text: &mut String, presets: &[(String, Vec<i64>)], gains: &[i64]) {
    if presets.is_empty() {
        return;
    }
    let own = std::iter::once(("Your own".to_owned(), None));
    let capital = crate::text::capitalize;
    let mut choice = Choice::new(own.chain(presets.iter().map(|(name, _)| (capital(name), Some(name.clone())))));
    let named = presets.iter().find(|(_, preset)| preset == gains).map(|(name, _)| name.clone());
    choice.pick(&named);
    line(ui, 31.0, |ui| {
        muted(ui, "Preset");
        if combo(ui, &mut choice, true, None) {
            if let Some(Some(name)) = choice.value() {
                text.clone_from(name);
            }
        }
    });
}

fn gradient(ui: &mut Ui, text: &mut String, most: usize) -> Understood {
    let Some(mut shown) = values::gradient(text) else { return false };
    let before = shown.clone();
    if shown.stops.len() > 1 {
        line(ui, 34.0, |ui| {
            muted(ui, "Once round in");
            spin_int(ui, &mut shown.ms, &DURATION, None);
        });
    }
    let mut gone = None;
    let several = shown.stops.len() > 1;
    for (i, (position, color)) in shown.stops.iter_mut().enumerate() {
        line(ui, 34.0, |ui| {
            if let Some(picked) = swatch(ui, color, &format!("Colour {}", i + 1)) {
                *color = picked;
            }
            if several {
                muted(ui, "at");
                spin_int(ui, position, &POSITION, None);
                if Button::new("Remove").show(ui).clicked() {
                    gone = Some(i);
                }
            }
        });
    }
    if let Some(i) = gone {
        shown.stops.remove(i);
    }
    if shown.stops.len() < most && Button::new("Add a colour").show(ui).clicked() {
        add_stop(&mut shown);
    }
    if shown != before {
        shown.stops.sort_by_key(|(position, _)| *position);
        *text = values::gradient_text(&shown);
    }
    true
}

fn add_stop(gradient: &mut Gradient) {
    let color = gradient.stops.last().map_or(FIRST_COLOR.to_owned(), |(_, color)| color.clone());
    let last = gradient.stops.last().map_or(0, |(position, _)| *position);
    if last < 100 {
        gradient.stops.push(((last + 101) / 2, color));
    } else {
        let before = gradient.stops.iter().rev().nth(1).map_or(0, |(position, _)| *position);
        let place = gradient.stops.len() - 1;
        gradient.stops.insert(place, ((before + last) / 2, color));
    }
}
