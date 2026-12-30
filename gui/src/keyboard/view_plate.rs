use super::KeyboardPage;
use super::board::Board;
use super::plate::{IRect, NUMPAD_X, PLATE_HEIGHT, PLATE_WIDTH, UNIT, area};
use super::screen::{HEIGHT, WIDTH};
use super::words::control_label;
use crate::theme::{ACCENT, CAP, EDGE, LIGHT, MUTED};
use crate::widgets::cap::{Press, paint};
use crate::widgets::paint::{fill, inset, outline};
use eframe::egui::{
    Color32, ColorImage, PointerButton, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, pos2, vec2,
};

pub fn plate_size() -> eframe::egui::Vec2 {
    let px = |v: f64| (v * UNIT).round_ties_even() as f32;
    vec2(px(PLATE_WIDTH), px(PLATE_HEIGHT))
}

fn on_page(origin: Pos2, r: IRect) -> Rect {
    Rect::from_min_size(origin + vec2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
}

fn on_plate(origin: Pos2, p: Pos2) -> (i32, i32) {
    ((p.x - origin.x).floor() as i32, (p.y - origin.y).floor() as i32)
}

impl KeyboardPage {
    pub fn show_plate(
        &mut self,
        ui: &mut Ui,
        origin: Pos2,
        around: Rect,
        texture: &mut Option<(String, TextureHandle)>,
    ) {
        if show_board(ui, &mut self.board, origin, around) {
            self.selection_changed();
        }
        self.show_wheel(ui, origin);
        let screen = on_page(origin, area(NUMPAD_X, 0.0, 3.0, 1.0));
        show_screen(ui, screen, 1.0, self, texture);
    }

    fn show_wheel(&mut self, ui: &Ui, origin: Pos2) {
        if !self.bindings_enabled {
            return;
        }
        let (wheel, button) = (wheel_rect(origin), wheel_button_rect(origin));
        let (up, down) = wheel.split_top_bottom_at_fraction(0.5);
        for (name, rect) in [("WHEEL_UP", up), ("WHEEL_DOWN", down), ("MEDIA_BUTTON", button)] {
            let response = ui.interact(rect, ui.id().with(name), Sense::click());
            if self.picked_control() == Some(name) {
                outline(ui.painter(), rect, 2.0, ACCENT);
            } else if response.hovered() {
                outline(ui.painter(), rect, 1.0, ACCENT);
            }
            let label = control_label(name).expect("a control the list has");
            if response.on_hover_text(format!("{label}: click to rebind it")).clicked() {
                self.pick_control(name);
            }
        }
        if self.picked_control() == Some("WHEEL_PRESS") {
            outline(ui.painter(), wheel, 2.0, ACCENT);
        }
    }
}

fn wheel_rect(origin: Pos2) -> Rect {
    on_page(origin, area(NUMPAD_X + 3.0, 0.0, 1.0, 0.58))
}

fn wheel_button_rect(origin: Pos2) -> Rect {
    on_page(origin, area(NUMPAD_X + 3.0, 0.62, 1.0, 0.38))
}

pub fn show_board(ui: &mut Ui, board: &mut Board, origin: Pos2, around: Rect) -> bool {
    let enabled = ui.is_enabled();
    let response =
        ui.interact(around, ui.id().with("plate"), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let pointer = response.hover_pos().or_else(|| response.interact_pointer_pos());
    let mut changed = false;
    if response.drag_started_by(PointerButton::Primary) {
        if let Some(from) = ui.input(|i| i.pointer.press_origin()).or(pointer) {
            changed |= board.begin_drag(on_plate(origin, from));
        }
    }
    if let Some(p) = response.interact_pointer_pos() {
        if response.dragged_by(PointerButton::Primary) {
            changed |= board.continue_drag(on_plate(origin, p));
        } else if response.clicked() {
            changed |= board.begin_drag(on_plate(origin, p));
        }
    }
    if response.drag_stopped() || response.clicked() {
        board.end_drag();
    }
    let mut tip = None;
    for (i, (name, cap)) in board.caps.iter().enumerate().filter(|(_, (name, _))| !board.absent.contains(name)) {
        let place = board.geometry[i];
        let hovered = pointer.is_some_and(|p| place.contains(on_plate(origin, p)));
        if hovered && !cap.tip.is_empty() {
            tip = Some(cap.tip.clone());
        }
        let press = Press { hovered, down: false, focus: false };
        let ledge = place.ledge.map(|r| on_page(origin, r));
        paint(ui, on_page(origin, place.body), ledge, cap, board.picked.contains(name), press, enabled && !cap.inert);
    }
    if board.has_wheel {
        paint_wheel(ui, origin);
    }
    if let Some(band) = board.band {
        let rect = on_page(origin, band);
        ui.painter().rect_filled(rect, 0.0, ACCENT.gamma_multiply(0.25));
        outline(ui.painter(), rect, 1.0, ACCENT);
    }
    if let Some(tip) = tip {
        response.on_hover_text(tip);
    }
    changed
}

fn paint_wheel(ui: &Ui, origin: Pos2) {
    let wheel = wheel_rect(origin);
    fill(ui.painter(), wheel, EDGE);
    let inner = inset(wheel, 2.0, 1.0, 2.0, 1.0);
    fill(ui.painter(), inner, Color32::from_rgb(0x2b, 0x2d, 0x30));
    let mut y = inner.top() + 1.0;
    while y < inner.bottom() - 1.0 {
        fill(ui.painter(), Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 1.0)), LIGHT);
        y += 3.0;
    }
    let media = wheel_button_rect(origin);
    fill(ui.painter(), media, EDGE);
    fill(ui.painter(), inset(media, 1.0, 1.0, 1.0, 2.0), CAP);
    let bar = Rect::from_center_size(pos2(media.center().x.floor(), media.center().y.floor()), vec2(16.0, 2.0));
    fill(ui.painter(), bar, MUTED);
}

pub(super) fn show_screen(
    ui: &Ui,
    rect: Rect,
    zoom: f32,
    page: &KeyboardPage,
    texture: &mut Option<(String, TextureHandle)>,
) {
    fill(ui.painter(), rect, Color32::BLACK);
    let (Some(pixels), Some(fb)) = (&page.screen_image, &page.screen_fb) else { return };
    if texture.as_ref().is_none_or(|(shown, _)| shown != fb) {
        let image = ColorImage::from_gray([WIDTH, HEIGHT], pixels);
        *texture = Some((fb.clone(), ui.ctx().load_texture("keyboard screen", image, TextureOptions::NEAREST)));
    }
    if let Some((_, handle)) = texture {
        let size = vec2(WIDTH as f32 * zoom, HEIGHT as f32 * zoom);
        let at = Rect::from_center_size(rect.center().floor(), size);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(handle.id(), at, uv, Color32::WHITE);
    }
}
