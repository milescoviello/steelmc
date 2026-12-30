use super::paint::{elide, fill, inset, outline, text_width};
use crate::theme::{
    ACCENT, ACCENT_DIM, CAP, CAP_HOVER, CAP_LIP, EDGE, INERT, INERT_TEXT, LIGHT, MUTED, OFF, OFF_TEXT, TEXT, WARN,
    small_size, tiny_size,
};
use eframe::egui::{Align2, Color32, FontId, Painter, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};

pub const TRAVEL_MM: f64 = 4.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cap {
    pub title: String,
    pub detail: String,
    pub fill: Option<f64>,
    pub marked: bool,
    pub protected: bool,
    pub inert: bool,
    pub live_mm: f64,
    pub fires_at: Option<f64>,
    pub tip: String,
    pub color: Option<String>,
}

impl Cap {
    pub fn new(title: &str) -> Cap {
        Cap { title: title.to_owned(), ..Cap::default() }
    }

    pub fn set_detail(&mut self, detail: impl Into<String>, fill: Option<f64>, marked: bool) {
        self.detail = detail.into();
        self.fill = fill;
        self.marked = marked;
        self.protected = false;
    }

    pub fn fired(&self) -> bool {
        self.fires_at.is_some_and(|at| self.live_mm >= at)
    }
}

pub fn keycap(ui: &mut Ui, rect: Rect, cap: &Cap, checked: bool) -> Response {
    let enabled = ui.is_enabled() && !cap.inert;
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, checked, &cap.title));
    let look =
        Press { hovered: response.hovered(), down: response.is_pointer_button_down_on(), focus: response.has_focus() };
    paint(ui, rect, None, cap, checked, look, enabled);
    if cap.tip.is_empty() { response } else { response.on_hover_text(&cap.tip) }
}

#[derive(Clone, Copy, Default)]
pub struct Press {
    pub hovered: bool,
    pub down: bool,
    pub focus: bool,
}

pub fn paint(ui: &Ui, body: Rect, ledge: Option<Rect>, cap: &Cap, checked: bool, press: Press, enabled: bool) {
    let sunk = checked || press.down || cap.fired();
    let draw = |p: &Painter, rect: Rect| {
        if cap.inert {
            fill(p, rect, EDGE);
            fill(p, inset(rect, 1.0, 1.0, 1.0, 1.0), INERT);
        } else {
            paint_cap(p, rect, cap, sunk, press, enabled);
            if checked {
                outline(p, inset(rect, 0.0, 0.0, 1.0, 1.0), 2.0, if enabled { ACCENT } else { LIGHT });
            } else if press.focus {
                outline(p, rect, 1.0, ACCENT);
            }
        }
    };
    match ledge {
        None => draw(ui.painter(), body),
        Some(ledge) => {
            let whole = body.union(ledge);
            let (top, _) = whole.split_top_bottom_at_y(ledge.bottom());
            let (_, bottom) = body.split_top_bottom_at_y(ledge.bottom());
            for part in [top, bottom] {
                draw(&ui.painter().with_clip_rect(part.intersect(ui.clip_rect())), whole);
            }
            let (edge, width) = match (checked && !cap.inert, enabled) {
                (true, true) => (ACCENT, 2.0),
                (true, false) => (LIGHT, 2.0),
                _ => (EDGE, 1.0),
            };
            let corner = pos2(body.left(), ledge.bottom());
            fill(
                ui.painter(),
                Rect::from_min_max(pos2(ledge.left(), corner.y - width), corner + vec2(width, 0.0)),
                edge,
            );
            fill(ui.painter(), Rect::from_min_max(corner, pos2(corner.x + width, body.bottom() + 1.0 - width)), edge);
        }
    }
    if cap.inert {
        let font = FontId::proportional(tiny_size());
        ui.painter().text(body.min + vec2(6.0, 4.0), Align2::LEFT_TOP, &cap.title, font, INERT_TEXT);
    } else {
        paint_labels(ui, face(body, sunk), cap, enabled);
    }
}

fn face(r: Rect, sunk: bool) -> Rect {
    let (top, lip) = if sunk { (3.0, 1.0) } else { (1.0, 4.0) };
    inset(r, 1.0, top, 1.0, lip)
}

fn paint_cap(p: &Painter, r: Rect, cap: &Cap, sunk: bool, press: Press, enabled: bool) {
    let face = face(r, sunk);
    fill(p, r, EDGE);
    fill(p, inset(r, 1.0, 1.0, 1.0, 1.0), CAP_LIP);
    fill(p, face, if enabled && press.hovered { CAP_HOVER } else { CAP });
    if let (Some(level), true) = (cap.fill, enabled) {
        shade(p, face, level, cap);
    }
    if !sunk {
        fill(p, Rect::from_min_max(face.min, pos2(face.right(), face.top() + 1.0)), LIGHT);
    }
    if let Some(color) = &cap.color {
        let strip = Rect::from_min_max(pos2(face.left() + 5.0, face.bottom() - 13.0), face.max - vec2(5.0, 5.0));
        fill(p, strip, EDGE);
        fill(p, inset(strip, 1.0, 1.0, 1.0, 1.0), super::swatch::color(color));
    }
}

fn paint_labels(ui: &Ui, face: Rect, cap: &Cap, enabled: bool) {
    let p = ui.painter();
    let inner = inset(face, 7.0, 4.0, 5.0, 3.0);
    let color = if enabled { TEXT } else { OFF_TEXT };
    let bold = crate::theme::bold_font();
    let fits = text_width(ui, &cap.title, &bold) <= face.right() - inner.left();
    let font = if fits { bold } else { FontId::proportional(tiny_size()) };
    p.text(inner.left_top(), Align2::LEFT_TOP, &cap.title, font, color);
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
    let dots = [(cap.marked, 9.0, WARN), (cap.protected, 16.0, TEXT)];
    for (_, from_right, color) in dots.into_iter().filter(|(shown, ..)| *shown && enabled) {
        fill(p, Rect::from_min_size(pos2(face.right() - from_right, face.top() + 5.0), vec2(4.0, 4.0)), color);
    }
}

fn shade(p: &Painter, face: Rect, level: f64, cap: &Cap) {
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

/// The firmware reports the battery in 21 steps.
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
