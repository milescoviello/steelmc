//! Drop-down lists: a raised box with the picked item and an arrow, and a plain list under it when opened.

use super::paint::{Look, arrow, fill, raised, snap, text_color, text_width};
use crate::theme::{EDGE, MUTED, OFF_TEXT, PRIMARY, TEXT, WELL, body_font};
use eframe::egui::{
    Align2, Id, Key, Popup, PopupCloseBehavior, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};

const ARROW: f32 = 22.0;
const ROW: f32 = 24.0;
const HEIGHT: f32 = 31.0;

/// Items with the value each stands for, and which one is picked (none, like an empty list).
#[derive(Clone, Debug, PartialEq)]
pub struct Choice<T> {
    pub items: Vec<(String, T)>,
    pub index: Option<usize>,
}

impl<T: PartialEq + Clone> Choice<T> {
    pub fn new(items: impl IntoIterator<Item = (String, T)>) -> Choice<T> {
        let items: Vec<_> = items.into_iter().collect();
        let index = if items.is_empty() { None } else { Some(0) };
        Choice { items, index }
    }

    pub fn value(&self) -> Option<&T> {
        self.index.map(|i| &self.items[i].1)
    }

    pub fn text(&self) -> &str {
        self.index.map_or("", |i| self.items[i].0.as_str())
    }

    pub fn find(&self, value: &T) -> Option<usize> {
        self.items.iter().position(|(_, v)| v == value)
    }

    /// Pick the item for `value`, if there is one; says whether the pick changed.
    pub fn pick(&mut self, value: &T) -> bool {
        let before = self.index;
        if let Some(i) = self.find(value) {
            self.index = Some(i);
        }
        before != self.index
    }

    /// Pick `value`, adding it at the end when the list doesn't offer it: shown rather than hidden.
    pub fn show_value(&mut self, value: &T, label: impl FnOnce(&T) -> String) {
        if self.find(value).is_none() {
            self.items.push((label(value), value.clone()));
        }
        self.pick(value);
    }

    /// The index as Qt counts it: -1 for none.
    pub fn qt_index(&self) -> i64 {
        self.index.map_or(-1, |i| i as i64)
    }

    pub fn texts(&self) -> Vec<String> {
        self.items.iter().map(|(text, _)| text.clone()).collect()
    }
}

/// The widest item, plus room for the padding and the arrow.
fn natural_width<T>(ui: &Ui, choice: &Choice<T>) -> f32 {
    let font = body_font();
    let widest = choice.items.iter().map(|(text, _)| text_width(ui, text, &font)).fold(0.0, f32::max);
    (widest + 13.0 + 12.0 + ARROW + 3.0).ceil()
}

/// A drop-down `width` wide (or as wide as its longest item). True when a different item was picked.
pub fn combo<T: PartialEq + Clone>(ui: &mut Ui, choice: &mut Choice<T>, enabled: bool, width: Option<f32>) -> bool {
    let width = width.unwrap_or_else(|| natural_width(ui, choice));
    let (id, rect) = ui.allocate_space(vec2(width, HEIGHT));
    combo_in(ui, id, snap(rect), choice, enabled)
}

fn combo_in<T: PartialEq + Clone>(ui: &mut Ui, id: Id, rect: Rect, choice: &mut Choice<T>, enabled: bool) -> bool {
    let enabled = enabled && ui.is_enabled();
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, enabled, choice.text()));
    raised(ui, rect, &response, enabled, Look::Normal);
    // cut off at the arrow, as Qt does, rather than shortened with an ellipsis
    let room = Rect::from_min_max(rect.min, pos2(rect.right() - ARROW - 2.0, rect.bottom()));
    let at = pos2(rect.left() + 13.0, rect.center().y - 0.5);
    ui.painter().with_clip_rect(room).text(at, Align2::LEFT_CENTER, choice.text(), body_font(), text_color(enabled));
    let p = ui.painter();
    arrow(p, pos2(rect.right() - ARROW / 2.0 - 1.0, rect.center().y), false, if enabled { MUTED } else { OFF_TEXT });
    let before = choice.index;
    if enabled && response.has_focus() {
        step_with_keys(ui, choice);
    }
    list(&response, rect.width(), choice);
    before != choice.index
}

fn step_with_keys<T>(ui: &Ui, choice: &mut Choice<T>) {
    let last = choice.items.len().saturating_sub(1);
    let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
    match choice.index {
        Some(i) if up && i > 0 => choice.index = Some(i - 1),
        Some(i) if down && i < last => choice.index = Some(i + 1),
        None if (up || down) && !choice.items.is_empty() => choice.index = Some(0),
        _ => {}
    }
}

/// The open list under the box.
fn list<T>(response: &Response, width: f32, choice: &mut Choice<T>) {
    let popup = Popup::menu(response)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .width(width)
        .gap(0.0)
        .frame(eframe::egui::Frame::new().fill(WELL).stroke(eframe::egui::Stroke::new(1.0_f32, EDGE)));
    popup.show(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (i, (text, _)) in choice.items.iter().enumerate() {
            let (rect, row) = ui.allocate_exact_size(vec2(width - 2.0, ROW), Sense::click());
            row.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, choice.index == Some(i), text));
            if row.hovered() {
                fill(ui.painter(), rect, PRIMARY);
            }
            let p = ui.painter();
            p.text(pos2(rect.left() + 6.0, rect.center().y), Align2::LEFT_CENTER, text, body_font(), TEXT);
            if row.clicked() {
                choice.index = Some(i);
            }
        }
    });
}

/// A text box with a list of ready-made entries under an arrow, raised like the other lists. Its response says
/// `changed` when the text changed, typed or picked.
pub fn editable(ui: &mut Ui, text: &mut String, presets: &[&str], placeholder: &str, width: f32) -> Response {
    let enabled = ui.is_enabled();
    let (id, rect) = ui.allocate_space(vec2(width, 32.0));
    let rect = snap(rect);
    let mut response = ui.interact(rect, id, Sense::hover());
    raised(ui, rect, &response, enabled, Look::Normal);
    let field =
        Rect::from_min_max(pos2(rect.left() + 9.0, rect.top() + 1.0), pos2(rect.right() - ARROW, rect.bottom() - 2.0));
    let typed = super::edit::bare_field(ui, field, text, placeholder, enabled).changed();
    let opener = Rect::from_min_max(pos2(rect.right() - ARROW, rect.top()), rect.max);
    let open = ui.interact(opener, id.with("open"), if enabled { Sense::click() } else { Sense::hover() });
    open.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, "Ready-made entries"));
    arrow(
        ui.painter(),
        pos2(opener.center().x - 1.0, opener.center().y),
        false,
        if enabled { MUTED } else { OFF_TEXT },
    );
    let mut picked = Choice::new(presets.iter().map(|p| ((*p).to_owned(), (*p).to_owned())));
    picked.index = picked.find(text);
    let before = picked.index;
    list(&open, width, &mut picked);
    if picked.index != before {
        picked.text().clone_into(text);
    }
    if typed || picked.index != before {
        response.mark_changed();
    }
    response
}
