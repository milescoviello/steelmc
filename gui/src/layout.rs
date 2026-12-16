//! Where things go on a page: margins, the header and status rows, and placing a panel in a given rect.

use crate::widgets::button::Button;
use crate::widgets::panel::{Status, heading, muted, status};
use eframe::egui::{Align, Layout, Rect, Ui, UiBuilder, pos2, vec2};

const HEADER: f32 = 34.0;
const BOTTOM: f32 = 30.0;
const GAP: f32 = 10.0;

/// The page inside its margins.
pub fn page_rect(ui: &Ui) -> Rect {
    let r = ui.max_rect();
    Rect::from_min_max(r.min + vec2(14.0, 12.0), r.max - vec2(14.0, 12.0))
}

/// The header row, the body, and the status row (with buttons) of a page.
pub fn rows(area: Rect) -> (Rect, Rect, Rect) {
    rows_with(area, BOTTOM)
}

/// As `rows`, with a status row `bottom` tall: one line of text when there are no buttons beside it.
pub fn rows_with(area: Rect, bottom: f32) -> (Rect, Rect, Rect) {
    let top = Rect::from_min_size(area.min, vec2(area.width(), HEADER));
    let bottom = Rect::from_min_max(pos2(area.left(), area.bottom() - bottom), area.max);
    let body = Rect::from_min_max(pos2(area.left(), top.bottom() + GAP), pos2(area.right(), bottom.top() - GAP));
    (top, body, bottom)
}

/// Lay out `add` inside `rect`, top down.
pub fn at<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)), add).inner
}

/// What's connected and its firmware on the left; `right` and Try again, when it's offered, on the right. True when
/// Try again was clicked.
pub fn header(ui: &mut Ui, title: &str, detail: &str, retry: bool, right: impl FnOnce(&mut Ui)) -> bool {
    let mut clicked = false;
    ui.horizontal_centered(|ui| {
        heading(ui, title);
        muted(ui, detail);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            right(ui);
            if retry {
                clicked = Button::new("Try again").show(ui).clicked();
            }
        });
    });
    clicked
}

/// The status line, with `buttons` at the right end (the first rightmost). Which were clicked.
pub fn bottom_row<const N: usize>(ui: &mut Ui, line: &Status, buttons: [Button<'_>; N]) -> [bool; N] {
    let r = ui.max_rect();
    let mut right = r.right();
    let mut clicked = [false; N];
    for (i, button) in buttons.into_iter().enumerate() {
        let width = button.width(ui);
        let rect = Rect::from_min_max(pos2(right - width, r.top()), pos2(right, r.top() + 30.0));
        clicked[i] = button.show_in(ui, rect).clicked();
        right -= width + 8.0;
    }
    let text = Rect::from_min_max(r.min, pos2(right, r.bottom()));
    ui.scope_builder(UiBuilder::new().max_rect(text).layout(Layout::left_to_right(Align::Center)), |ui| {
        status(ui, line);
    });
    clicked
}
