//! Numbers: spin boxes with arrows on the right, and sliders with a lit groove up to the handle.

use super::paint::{Look, arrow, fill, inset, raised, snap, text_width};
use crate::theme::{ACCENT, CAP_HOVER, EDGE, LIGHT, MUTED, OFF, OFF_TEXT, TEXT, body_font};
use eframe::egui::{Id, Key, Rect, Response, Sense, TextEdit, Ui, UiBuilder, WidgetInfo, WidgetType, pos2, vec2};
use std::ops::RangeInclusive;

const ARROWS: f32 = 24.0;

/// What a spin box takes: its range, how far an arrow moves it, decimals shown, and a unit after the number.
#[derive(Clone, Copy)]
pub struct Spin {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub decimals: usize,
    pub suffix: &'static str,
}

impl Spin {
    pub fn format(&self, value: f64) -> String {
        format!("{value:.*}{}", self.decimals, self.suffix)
    }

    /// Typed text as a value in range, or None when it isn't a number.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let number: f64 = text.trim().trim_end_matches(self.suffix.trim()).trim().parse().ok()?;
        Some(self.fit(number))
    }

    /// In range and rounded to the decimals shown, as Qt keeps it: through the text it would show, so 0.35 (just
    /// under, in binary) is 0.3.
    pub fn fit(&self, value: f64) -> f64 {
        let shown: f64 = format!("{:.*}", self.decimals, value.clamp(self.min, self.max)).parse().unwrap_or(self.min);
        shown.clamp(self.min, self.max)
    }
}

/// A spin box. True when its value changed: an arrow, the wheel, or typing finished with Enter or by leaving it.
pub fn spin(ui: &mut Ui, value: &mut f64, spec: &Spin, width: Option<f32>) -> bool {
    let enabled = ui.is_enabled();
    let font = body_font();
    let natural = [spec.min, spec.max].map(|v| text_width(ui, &spec.format(v), &font)).into_iter().fold(0.0, f32::max);
    let width = width.unwrap_or((natural + 14.0 + ARROWS + 4.0).ceil());
    let (id, rect) = ui.allocate_space(vec2(width, 34.0));
    let rect = snap(rect);
    let outer = ui.interact(rect, id, Sense::hover());
    outer.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, enabled, spec.format(*value)));
    raised(ui, rect, &outer, enabled, Look::Normal);
    let before = *value;
    let typed = typing(ui, id, inset(rect, 1.0, 1.0, ARROWS, 2.0), value, spec, enabled);
    let mut step = arrows(ui, id, rect, enabled);
    if enabled && outer.hovered() {
        let wheel = ui.input(|i| i.raw_scroll_delta.y);
        step += f64::from(wheel.signum()) * f64::from(u8::from(wheel != 0.0));
    }
    if typed.has_focus() {
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        step += f64::from(u8::from(up)) - f64::from(u8::from(down));
    }
    if step != 0.0 {
        *value = spec.fit(*value + step * spec.step);
        ui.data_mut(|d| d.remove::<String>(id));
    }
    (*value - before).abs() > 0.0
}

/// The text part. Typing is kept aside until it's finished, as Qt does without keyboard tracking.
fn typing(ui: &mut Ui, id: Id, rect: Rect, value: &mut f64, spec: &Spin, enabled: bool) -> Response {
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| spec.format(*value));
    let edit = TextEdit::singleline(&mut text)
        .frame(false)
        .font(body_font())
        .text_color(if enabled { TEXT } else { OFF_TEXT })
        .desired_width(rect.width())
        .vertical_align(eframe::egui::Align::Center);
    let salt = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect)).add_enabled(enabled, edit);
    if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        if response.lost_focus() {
            if let Some(typed) = spec.parse(&text) {
                *value = typed;
            }
        }
        ui.data_mut(|d| d.remove::<String>(id));
    }
    response
}

/// The up and down arrows; +1, -1 or 0 for a click on one this frame.
fn arrows(ui: &Ui, id: Id, rect: Rect, enabled: bool) -> f64 {
    let column = Rect::from_min_max(
        pos2(rect.right() - ARROWS, rect.top() + 1.0),
        pos2(rect.right() - 1.0, rect.bottom() - 2.0),
    );
    let halves = [
        (Rect::from_min_max(column.min, pos2(column.right(), column.center().y)), true),
        (Rect::from_min_max(pos2(column.left(), column.center().y), column.max), false),
    ];
    let mut step = 0.0;
    for (half, up) in halves {
        let response = ui.interact(half, id.with(up), if enabled { Sense::click() } else { Sense::hover() });
        if enabled && response.hovered() {
            fill(ui.painter(), half, CAP_HOVER);
        }
        arrow(ui.painter(), half.center(), up, if enabled { MUTED } else { OFF_TEXT });
        if response.clicked() {
            step += if up { 1.0 } else { -1.0 };
        }
    }
    step
}

/// A whole-number spin box, as `spin`.
pub fn spin_int(ui: &mut Ui, value: &mut i64, spec: &Spin, width: Option<f32>) -> bool {
    let mut shown = *value as f64;
    let changed = spin(ui, &mut shown, spec, width);
    *value = shown as i64;
    changed
}

/// A slider across (or up, `vertical`) `length` points. Its response says `changed` when the value moved.
pub fn slider(ui: &mut Ui, value: &mut i64, range: RangeInclusive<i64>, vertical: bool, length: f32) -> Response {
    let enabled = ui.is_enabled();
    let size = if vertical { vec2(18.0, length) } else { vec2(length, 18.0) };
    let (rect, mut response) =
        ui.allocate_exact_size(size, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::slider(enabled, *value as f64, ""));
    let (min, max) = (*range.start(), *range.end());
    let span = (max - min).max(1) as f32;
    let travel = if vertical { rect.height() } else { rect.width() } - 12.0;
    let before = *value;
    if let Some(pos) = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on()) {
        let along = if vertical { rect.bottom() - 6.0 - pos.y } else { pos.x - rect.left() - 6.0 };
        *value = min + ((along / travel).clamp(0.0, 1.0) * span).round() as i64;
    }
    if response.has_focus() {
        let (less, more) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp),
            )
        });
        *value = (*value + i64::from(more) - i64::from(less)).clamp(min, max);
    }
    if *value != before {
        response.mark_changed();
    }
    let at = 6.0 + (*value - min) as f32 / span * travel;
    paint_slider(ui, &response, snap(rect), at, vertical, enabled);
    response
}

fn paint_slider(ui: &Ui, response: &Response, rect: Rect, at: f32, vertical: bool, enabled: bool) {
    if vertical {
        paint_upright(ui, rect, at, enabled);
        return;
    }
    let p = ui.painter();
    let y = rect.center().y.round();
    let groove = Rect::from_min_max(pos2(rect.left(), y - 3.0), pos2(rect.right(), y + 3.0));
    let x = (rect.left() + at).round();
    fill(p, groove, EDGE);
    fill(p, Rect::from_min_max(pos2(groove.left(), groove.bottom() - 1.0), groove.max), LIGHT);
    fill(p, Rect::from_min_max(groove.min, pos2(x, groove.bottom())), if enabled { ACCENT } else { LIGHT });
    let handle = Rect::from_min_max(pos2(x - 6.0, rect.top()), pos2(x + 6.0, rect.bottom()));
    let focus = enabled && response.has_focus();
    fill(p, handle, if focus { ACCENT } else { EDGE });
    let top = if focus {
        ACCENT
    } else if enabled {
        LIGHT
    } else {
        OFF
    };
    fill(p, Rect::from_min_max(handle.min, pos2(handle.right(), handle.top() + 1.0)), top);
    fill(p, inset(handle, 1.0, 1.0, 1.0, 2.0), if enabled { CAP_HOVER } else { OFF });
}

/// An upright slider, in the plain style Qt gives the equalizer: a thin groove, blue below a small grey handle.
fn paint_upright(ui: &Ui, rect: Rect, at: f32, enabled: bool) {
    let p = ui.painter();
    let x = rect.center().x.round();
    let y = (rect.bottom() - at).round();
    let groove = Rect::from_min_max(pos2(x - 2.0, rect.top() + 6.0), pos2(x + 2.0, rect.bottom() - 6.0));
    fill(p, Rect::from_min_max(groove.min, pos2(groove.right(), y)), GROOVE);
    fill(p, Rect::from_min_max(pos2(groove.left(), y), groove.max), if enabled { LIT_GROOVE } else { LIGHT });
    let handle = Rect::from_min_max(pos2(x - 6.0, y - 6.0), pos2(x + 6.0, y + 6.0));
    fill(p, handle, HANDLE_EDGE);
    fill(p, inset(handle, 1.0, 1.0, 1.0, 1.0), HANDLE_LIGHT);
    fill(p, inset(handle, 2.0, 2.0, 2.0, 2.0), if enabled { HANDLE } else { OFF });
}

const GROOVE: eframe::egui::Color32 = eframe::egui::Color32::from_rgb(0x3a, 0x3c, 0x3f);
const LIT_GROOVE: eframe::egui::Color32 = eframe::egui::Color32::from_rgb(0x45, 0x69, 0xe5);
const HANDLE: eframe::egui::Color32 = eframe::egui::Color32::from_rgb(0x4a, 0x4d, 0x51);
const HANDLE_LIGHT: eframe::egui::Color32 = eframe::egui::Color32::from_rgb(0x5a, 0x5d, 0x61);
const HANDLE_EDGE: eframe::egui::Color32 = eframe::egui::Color32::from_rgb(0x3d, 0x40, 0x43);
