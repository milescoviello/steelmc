use super::{GAIN_LIMIT, Side, SoundPage};
use crate::layout::{at, bottom_row, header, page_rect, rows};
use crate::widgets::bands::{bands, let_go};
use crate::widgets::button::Button;
use crate::widgets::check::checkbox;
use crate::widgets::choice::combo;
use crate::widgets::number::slider;
use crate::widgets::panel::{line, muted, note, split, well};
use arctis::protocol::EQ_BANDS;
use eframe::egui::{Rect, Ui, vec2};

const GAP: f32 = 10.0;

impl SoundPage {
    pub fn show(&mut self, ui: &mut Ui) {
        self.held = ui.input(|i| i.pointer.any_down());
        let (top, body, bottom) = rows(page_rect(ui));
        at(ui, top, |ui| {
            if header(ui, None, (&self.title, &self.detail), self.retry, |_| {}) {
                self.refresh();
            }
        });
        at(ui, body, |ui| ui.add_enabled_ui(self.content, |ui| self.body(ui)));
        at(ui, bottom, |ui| {
            let button = if self.on { Button::new("Turn off") } else { Button::new("Turn on").primary() };
            if bottom_row(ui, &self.status, [button.enabled(self.content && !self.turning)])[0] {
                self.turn(!self.on);
            }
        });
    }

    fn body(&mut self, ui: &mut Ui) {
        let columns = split(ui, &[3.0, 5.0], GAP, ui.max_rect().height());
        let halves = |column: Rect| {
            let size = vec2(column.width(), (column.height() - GAP) / 2.0);
            [column.min, column.min + vec2(0.0, size.y + GAP)].map(|min| Rect::from_min_size(min, size))
        };
        let [mix, place] = halves(columns[0]);
        at(ui, mix, |ui| well(ui, mix.size(), Some("Game and Chat"), |ui| self.game_and_chat(ui)));
        at(ui, place, |ui| well(ui, place.size(), Some("Output and microphone"), |ui| self.places(ui)));
        let [output, mic] = halves(columns[1]);
        for (rect, title, side) in [(output, "Equalizer", Side::Output), (mic, "Microphone equalizer", Side::Mic)] {
            at(ui, rect, |ui| well(ui, rect.size(), Some(title), |ui| self.show_equalizer(ui, side)));
        }
    }

    fn game_and_chat(&mut self, ui: &mut Ui) {
        if checkbox(ui, &mut self.mix, "Separate Game and Chat outputs") {
            self.mix_picked();
        }
        note(ui, "Pick SteelMC Game as the output in your game, and SteelMC Chat in your voice chat.");
        ui.add_enabled_ui(self.mix && self.balance_enabled, |ui| {
            line(ui, 18.0, |ui| {
                muted(ui, "Game");
                let length = ui.available_width() - 40.0;
                let moved = slider(ui, &mut self.balance, -100..=100, false, length);
                if moved.changed() {
                    self.balance_moved();
                }
                if let_go(&moved) {
                    self.balance_picked();
                }
                muted(ui, "Chat");
            });
        });
        note(ui, if self.mix { &self.mix_text } else { "" });
    }

    fn places(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        muted(ui, "Output");
        if combo(ui, &mut self.output, true, Some(width)) {
            self.output_picked();
        }
        muted(ui, "Microphone");
        if combo(ui, &mut self.mic, true, Some(width)) {
            self.mic_picked();
        }
        if checkbox(ui, &mut self.at_login, "Start when I log in") {
            self.at_login_picked();
        }
    }

    fn show_equalizer(&mut self, ui: &mut Ui, side: Side) {
        line(ui, 31.0, |ui| {
            muted(ui, "Preset");
            if combo(ui, &mut self.equalizer(side).preset, true, None) {
                self.preset_picked(side);
            }
        });
        let area = ui.available_rect_before_wrap();
        if bands(ui, area, &mut self.equalizer(side).gains, &EQ_BANDS, &(-GAIN_LIMIT..=GAIN_LIMIT)) {
            self.gains_picked(side);
        }
    }
}
