//! Drawing shared by the widgets: flat fills on whole pixels, so edges stay as hard as the Qt look they follow.

use crate::theme::{ACCENT, CAP, CAP_HOVER, CAP_LIP, EDGE, LIGHT, OFF, OFF_TEXT, PRIMARY, PRIMARY_HOVER, TEXT};
use eframe::egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Ui, pos2, vec2};

pub fn fill(p: &Painter, r: Rect, color: Color32) {
    p.rect_filled(r, CornerRadius::ZERO, color);
}

/// The rect shrunk by `left`, `top`, `right`, `bottom`.
pub fn inset(r: Rect, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    Rect::from_min_max(pos2(r.left() + left, r.top() + top), pos2(r.right() - right, r.bottom() - bottom))
}

/// Whole points, so one-point borders land on single pixels at normal scale.
pub fn snap(r: Rect) -> Rect {
    Rect::from_min_max(r.min.round(), r.max.round())
}

/// A one-point outline inside `r`.
pub fn outline(p: &Painter, r: Rect, width: f32, color: Color32) {
    fill(p, Rect::from_min_max(r.min, pos2(r.right(), r.top() + width)), color);
    fill(p, Rect::from_min_max(pos2(r.left(), r.bottom() - width), r.max), color);
    fill(p, Rect::from_min_max(r.min, pos2(r.left() + width, r.bottom())), color);
    fill(p, Rect::from_min_max(pos2(r.right() - width, r.top()), r.max), color);
}

/// How a raised control looks right now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Normal,
    Primary,
    /// A segment of a choice that's picked.
    Picked,
}

/// A raised control: lit top edge, heavy bottom edge, its face in between. `r` is the whole control.
pub fn raised(ui: &Ui, r: Rect, response: &Response, enabled: bool, look: Look) {
    let p = ui.painter();
    let down = enabled && response.is_pointer_button_down_on();
    let hover = enabled && response.hovered();
    let focus = enabled && response.has_focus();
    let (face, top) = match (enabled, look) {
        (false, _) => (OFF, OFF),
        (true, Look::Picked) => (CAP_LIP, ACCENT),
        (true, _) if down => (CAP_LIP, EDGE),
        (true, Look::Primary) => (if hover { PRIMARY_HOVER } else { PRIMARY }, ACCENT),
        (true, Look::Normal) => (if hover { CAP_HOVER } else { CAP }, LIGHT),
    };
    let edge = if focus || look == Look::Picked && enabled { ACCENT } else { EDGE };
    fill(p, r, edge);
    fill(p, Rect::from_min_max(r.min, pos2(r.right(), r.top() + 1.0)), if focus { ACCENT } else { top });
    fill(p, inset(r, 1.0, 1.0, 1.0, 2.0), face);
}

pub fn text_color(enabled: bool) -> Color32 {
    if enabled { TEXT } else { OFF_TEXT }
}

/// Text drawn with its top-left, centre or other anchor at `pos`; returns the rect it took.
pub fn text(p: &Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32) -> Rect {
    p.text(pos, anchor, text, font, color)
}

/// How wide this text is in this font.
pub fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), TEXT).size().x
}

/// `text`, cut with an ellipsis to fit `width`.
pub fn elide(ui: &Ui, text: &str, font: &FontId, width: f32) -> String {
    if text_width(ui, text, font) <= width {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let cut: String = chars.iter().collect::<String>() + "\u{2026}";
        if text_width(ui, &cut, font) <= width {
            return cut;
        }
    }
    String::new()
}

/// A hard little triangle pointing down (or up), as the arrows on combos and spin boxes.
pub fn arrow(p: &Painter, centre: Pos2, up: bool, color: Color32) {
    let (w, h) = (9.0, 6.0);
    let (tip, base) = if up { (-h / 2.0, h / 2.0) } else { (h / 2.0, -h / 2.0) };
    let points = vec![centre + vec2(-w / 2.0, base), centre + vec2(w / 2.0, base), centre + vec2(0.0, tip)];
    p.add(eframe::egui::Shape::convex_polygon(points, color, eframe::egui::Stroke::NONE));
}
