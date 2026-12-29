use super::number::slider;
use crate::layout::at;
use crate::theme::{MUTED, body_font};
use arctis::protocol::EQ_BANDS;
use eframe::egui::{Align2, Rect, Response, Sense, Ui, pos2, vec2};
use std::ops::RangeInclusive;

pub fn bands(ui: &mut Ui, area: Rect, tenths_of_db: &mut [i64; 10], range: &RangeInclusive<i64>) -> bool {
    let width = area.width() / tenths_of_db.len() as f32;
    let mut released = false;
    for (i, (gain, name)) in tenths_of_db.iter_mut().zip(EQ_BANDS).enumerate() {
        let left = area.left() + i as f32 * width;
        let column = Rect::from_min_size(pos2(left, area.top()), vec2(width, area.height()));
        released |= band(ui, column, gain, range, name);
    }
    ui.allocate_rect(area, Sense::hover());
    released
}

/// While it's dragged a slider changes with every step, too often to send each one to a device.
pub fn let_go(slider: &Response) -> bool {
    slider.drag_stopped() || slider.clicked() || (slider.changed() && !slider.is_pointer_button_down_on())
}

pub fn gain_text(gain: i64) -> String {
    format!("{:+.1}", gain as f64 / 10.0)
}

fn band(ui: &mut Ui, column: Rect, gain: &mut i64, range: &RangeInclusive<i64>, name: &str) -> bool {
    let x = column.center().x;
    for (y, text) in [(column.top() + 9.0, gain_text(*gain)), (column.bottom() - 9.0, name.to_owned())] {
        ui.painter().text(pos2(x, y), Align2::CENTER_CENTER, text, body_font(), MUTED);
    }
    let track = Rect::from_min_max(pos2(x - 9.0, column.top() + 22.0), pos2(x + 9.0, column.bottom() - 22.0));
    let moved = at(ui, track, |ui| slider(ui, gain, range.clone(), true, track.height()));
    let_go(&moved)
}
