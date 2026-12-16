//! Keycaps, with machined edges and a front lip and no glow, and the mouse's battery gauge.

use super::paint::{elide, fill, inset, outline};
use crate::theme::{
    ACCENT, ACCENT_DIM, CAP, CAP_HOVER, CAP_LIP, EDGE, INERT, INERT_TEXT, LIGHT, MUTED, OFF, OFF_TEXT, TEXT, WARN,
    small_size, tiny_size,
};
use eframe::egui::{Align2, Color32, FontId, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};

/// Travel of a key, in mm.
pub const TRAVEL_MM: f64 = 4.0;

/// What a keycap shows. `fill` shades it from the top down; `live_mm` is how far it's pressed right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cap {
    pub title: String,
    pub detail: String,
    pub fill: Option<f64>,
    pub marked: bool,
    pub inert: bool,
    pub live_mm: f64,
    pub fires_at: Option<f64>,
    pub tip: String,
}

impl Cap {
    pub fn new(title: &str) -> Cap {
        Cap { title: title.to_owned(), ..Cap::default() }
    }

    pub fn set_detail(&mut self, detail: impl Into<String>, fill: Option<f64>, marked: bool) {
        self.detail = detail.into();
        self.fill = fill;
        self.marked = marked;
    }

    pub fn fired(&self) -> bool {
        self.fires_at.is_some_and(|at| self.live_mm >= at)
    }
}

/// The cap filling `rect`. Clicks only reach a cap that isn't inert.
pub fn keycap(ui: &mut Ui, rect: Rect, cap: &Cap, checked: bool) -> Response {
    let enabled = ui.is_enabled() && !cap.inert;
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, checked, &cap.title));
    let look =
        Press { hovered: response.hovered(), down: response.is_pointer_button_down_on(), focus: response.has_focus() };
    paint(ui, rect, cap, checked, look, enabled);
    if cap.tip.is_empty() { response } else { response.on_hover_text(&cap.tip) }
}

/// How a cap is being touched right now.
#[derive(Clone, Copy, Default)]
pub struct Press {
    pub hovered: bool,
    pub down: bool,
    pub focus: bool,
}

/// A cap drawn in `rect`, for a plate that handles the pointer itself.
pub fn paint(ui: &Ui, rect: Rect, cap: &Cap, checked: bool, press: Press, enabled: bool) {
    if cap.inert {
        paint_inert(ui, rect, cap);
    } else {
        paint_cap(ui, rect, cap, checked, press, enabled);
    }
}

fn paint_inert(ui: &Ui, r: Rect, cap: &Cap) {
    let p = ui.painter();
    fill(p, r, EDGE);
    fill(p, inset(r, 1.0, 1.0, 1.0, 1.0), INERT);
    p.text(
        pos2(r.left() + 6.0, r.top() + 4.0),
        Align2::LEFT_TOP,
        &cap.title,
        FontId::proportional(tiny_size()),
        INERT_TEXT,
    );
}

fn paint_cap(ui: &Ui, r: Rect, cap: &Cap, checked: bool, press: Press, enabled: bool) {
    let p = ui.painter();
    let sunk = checked || press.down || cap.fired();
    let (top, lip) = if sunk { (3.0, 1.0) } else { (1.0, 4.0) };
    let face = Rect::from_min_max(pos2(r.left() + 1.0, r.top() + top), pos2(r.right() - 1.0, r.bottom() - lip));
    fill(p, r, EDGE);
    fill(p, inset(r, 1.0, 1.0, 1.0, 1.0), CAP_LIP);
    fill(p, face, if enabled && press.hovered { CAP_HOVER } else { CAP });
    if let (Some(level), true) = (cap.fill, enabled) {
        shade(ui, face, level, cap);
    }
    if !sunk {
        fill(p, Rect::from_min_max(face.min, pos2(face.right(), face.top() + 1.0)), LIGHT);
    }
    let inner = inset(face, 7.0, 4.0, 5.0, 3.0);
    let color = if enabled { TEXT } else { OFF_TEXT };
    p.text(inner.left_top(), Align2::LEFT_TOP, &cap.title, crate::theme::bold_font(), color);
    let detail = if cap.live_mm > 0.0 { format!("{:.1}", cap.live_mm) } else { cap.detail.clone() };
    if !detail.is_empty() {
        let font = FontId::proportional(small_size());
        let strong = cap.marked || cap.live_mm > 0.0;
        let shade = if !enabled {
            color
        } else if strong {
            TEXT
        } else {
            MUTED
        };
        p.text(inner.left_bottom(), Align2::LEFT_BOTTOM, elide(ui, &detail, &font, inner.width()), font, shade);
    }
    if cap.marked && enabled {
        fill(p, Rect::from_min_size(pos2(face.right() - 9.0, face.top() + 5.0), vec2(4.0, 4.0)), WARN);
    }
    if checked {
        outline(p, inset(r, 0.0, 0.0, 1.0, 1.0), 2.0, if enabled { ACCENT } else { LIGHT });
    } else if press.focus {
        outline(p, r, 1.0, ACCENT);
    }
}

/// Where the key fires, as a shade from the top, and how far it's pressed now, filled solid.
fn shade(ui: &Ui, face: Rect, level: f64, cap: &Cap) {
    let p = ui.painter();
    let height = (face.height() * level.clamp(0.0, 1.0) as f32).round();
    fill(p, Rect::from_min_size(face.min, vec2(face.width(), height)), ACCENT.gamma_multiply(80.0 / 255.0));
    if cap.live_mm > 0.0 {
        let pressed = (face.height() * (cap.live_mm / TRAVEL_MM).min(1.0) as f32).round();
        let color = if cap.fired() { ACCENT } else { ACCENT_DIM };
        fill(p, Rect::from_min_size(face.min, vec2(face.width(), pressed)), color);
    }
    let line = if cap.live_mm > 0.0 { TEXT } else { ACCENT };
    fill(p, Rect::from_min_size(pos2(face.left(), face.top() + height), vec2(face.width(), 1.0)), line);
}

/// The battery's 21 levels as a segmented gauge, the same steps the firmware uses. Amber when low.
pub fn battery_meter(ui: &mut Ui, level: u8, charging: bool, tip: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(21.0 * 7.0 + 3.0, 18.0), Sense::hover());
    let p = ui.painter();
    fill(p, rect, EDGE);
    let low = level <= 4 && !charging;
    for i in 0..21u8 {
        let cell = Rect::from_min_size(pos2(rect.left() + 2.0 + f32::from(i) * 7.0, rect.top() + 2.0), vec2(5.0, 14.0));
        let color: Color32 = match (i < level, low) {
            (true, true) => WARN,
            (true, false) => ACCENT,
            (false, _) => OFF,
        };
        fill(p, cell, color);
    }
    if !tip.is_empty() {
        response.on_hover_text(tip);
    }
}
