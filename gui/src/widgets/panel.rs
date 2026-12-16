//! Panels and text: recessed wells on the chassis, titles, muted notes and the status line.

use super::paint::{fill, inset, snap};
use crate::theme::{BAD, EDGE, LIGHT, MUTED, TEXT, WARN, WELL, WELL_SIDE, body_font, title_font};
use eframe::egui::{Label, Rect, RichText, Sense, Shape, Ui, UiBuilder, Vec2, pos2};

/// A recessed panel at least `size`, growing down to fit what's in it, with an optional title at the top.
pub fn well<R>(ui: &mut Ui, size: Vec2, title: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let behind = ui.painter().add(Shape::Noop);
    let top_left = ui.cursor().min;
    let inner_max = Rect::from_min_size(top_left, size);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inset(inner_max, 12.0, 10.0, 12.0, 12.0)));
    child.spacing_mut().item_spacing = eframe::egui::vec2(8.0, 8.0);
    if let Some(text) = title {
        heading(&mut child, text);
    }
    let out = add(&mut child);
    let used = child.min_rect().bottom() + 12.0;
    let rect = snap(Rect::from_min_max(top_left, pos2(top_left.x + size.x, used.max(top_left.y + size.y))));
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().set(behind, well_shape(rect));
    out
}

fn well_shape(r: Rect) -> Shape {
    let edge = |min: eframe::egui::Pos2, max: eframe::egui::Pos2, color| {
        Shape::rect_filled(Rect::from_min_max(min, max), 0.0, color)
    };
    Shape::Vec(vec![
        edge(r.min, r.max, EDGE),
        edge(pos2(r.left(), r.bottom() - 1.0), r.max, LIGHT),
        edge(pos2(r.right() - 1.0, r.top()), pos2(r.right(), r.bottom() - 1.0), WELL_SIDE),
        Shape::rect_filled(inset(r, 1.0, 1.0, 1.0, 1.0), 0.0, WELL),
    ])
}

/// A plain panel fill, for strips like the tab bar.
pub fn band(ui: &Ui, rect: Rect, color: eframe::egui::Color32) {
    fill(ui.painter(), rect, color);
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).font(title_font()).color(TEXT)).wrap());
}

pub fn label(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).font(body_font()).color(TEXT)).extend());
}

/// Quieter text, on one line.
pub fn muted(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).font(body_font()).color(MUTED)).extend());
}

/// Quieter text that wraps to the room it has.
pub fn note(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).font(body_font()).color(MUTED)).wrap());
}

/// `add`, then space up to `width` from where it started: a column of labels lining up.
pub fn cell(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let start = ui.cursor().left();
    add(ui);
    let used = ui.min_rect().right() - start;
    ui.add_space((width - used - ui.spacing().item_spacing.x).max(0.0));
}

/// A row `height` tall with everything in it centred on one line, as Qt lines up a label with its control.
pub fn line<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = eframe::egui::vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, eframe::egui::Layout::left_to_right(eframe::egui::Align::Center), add).inner
}

/// The widest of these texts.
pub fn widest(ui: &Ui, texts: &[&str]) -> f32 {
    texts.iter().map(|t| super::paint::text_width(ui, t, &body_font())).fold(0.0, f32::max)
}

/// What the status line says, and how: "" plain, "warn" or "bad".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub kind: String,
}

impl Status {
    pub fn say(&mut self, text: impl Into<String>, kind: &str) {
        self.text = text.into();
        kind.clone_into(&mut self.kind);
    }
}

pub fn status(ui: &mut Ui, status: &Status) {
    let color = match status.kind.as_str() {
        "warn" => WARN,
        "bad" => BAD,
        _ => MUTED,
    };
    ui.add(Label::new(RichText::new(&status.text).font(body_font()).color(color)).wrap());
}

/// `width` split by `weights` with `gap` between, as rects `height` tall from the cursor.
pub fn split(ui: &Ui, weights: &[f32], gap: f32, height: f32) -> Vec<Rect> {
    let area = ui.available_rect_before_wrap();
    let total: f32 = weights.iter().sum();
    let room = area.width() - gap * (weights.len() as f32 - 1.0);
    let mut x = area.left();
    weights
        .iter()
        .map(|w| {
            let width = (room * w / total).floor();
            let rect = Rect::from_min_size(pos2(x, area.top()), eframe::egui::vec2(width, height));
            x += width + gap;
            rect
        })
        .collect()
}
