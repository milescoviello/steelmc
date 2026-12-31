use super::input::{Input, Setting};
use super::keys_plate::PerKey;
use super::sections::{Section, columns};
use super::{Detail, DevicesPage, controls, name_of};
use crate::keyboard::view_plate::show_board;
use crate::layout::{at, bottom_row, page_rect, rows_with};
use crate::widgets::button::Button;
use crate::widgets::check::{checkbox, radio};
use crate::widgets::choice::{Choice, combo, editable};
use crate::widgets::edit::line_edit;
use crate::widgets::number::{Spin, slider, spin_int};
use crate::widgets::paint::text_width;
use crate::widgets::panel::{cell, heading, label, line, muted, note, split, status, well, widest};
use crate::widgets::swatch::swatch;
use eframe::egui::{Align, Context, Label, Layout, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

const REPORT_TIP: &str = "Opens a GitHub issue in your browser with what Linux knows about this device filled in. \
                          Nothing is sent until you press Submit there.";
const ISO_TIP: &str = "With a tall Enter and a key between left Shift and Z. This keyboard doesn't say which it is.";
const KEEP: &str = "Set it again after a replug";
const KEEP_TIP: &str = "The keyboard forgets this one when it loses power, and can't save it. With this on, steelmc sets \
                        it again each time the keyboard is plugged in, and at every login.";
const TEST: &str = "Test this device";
const FIRST_TO_TEST: &str = "You'd be the first. Each setting is tried while you watch, then put back.";
const TEST_TIP: &str = "Tries each setting with you watching, one at a time, and puts it back. Nothing is saved to \
                         the device. At the end, Report how it went sends the results.";

impl DevicesPage {
    pub fn show(&mut self, ui: &mut Ui) {
        self.ask_to_save(ui.ctx());
        let (top, body, bottom) = rows_with(page_rect(ui), 19.0);
        at(ui, top, |ui| {
            ui.horizontal_centered(|ui| {
                heading(ui, "Other devices");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Button::new("Look again").show(ui).clicked() {
                        self.refresh();
                    }
                });
            });
        });
        at(ui, body, |ui| {
            let columns = split(ui, &[2.0, 5.0], 10.0, body.height());
            at(ui, columns[0], |ui| well(ui, columns[0].size(), Some("Plugged in"), |ui| self.list(ui)));
            at(ui, columns[1], |ui| well(ui, columns[1].size(), None, |ui| self.detail(ui)));
        });
        at(ui, bottom, |ui| status(ui, &self.status));
    }

    pub(super) fn ask_to_save(&mut self, ctx: &Context) {
        if let Some(then) = crate::ask::dialog(ctx, &mut self.asking) {
            self.agreed(then);
        }
    }

    pub(super) fn tab_body(&mut self, ui: &mut Ui, kind: &str) {
        let Detail::Settings { title, .. } = self.detail.clone() else {
            let whole = ui.max_rect().size();
            well(ui, whole, None, |ui| self.detail(ui));
            return;
        };
        if self.guided.is_none() {
            self.keyboard_picture(ui);
        }
        let columns = split(ui, &[3.0, 1.0], 10.0, ui.max_rect().bottom() - ui.cursor().top());
        at(ui, columns[0], |ui| {
            if self.guided.is_some() {
                well(ui, columns[0].size(), None, |ui| self.check_panel(ui, &title));
            } else {
                self.all_settings(ui);
            }
        });
        let about = format!("About this {kind}");
        at(ui, columns[1], |ui| well(ui, columns[1].size(), Some(&about), |ui| self.about(ui)));
    }

    fn keyboard_picture(&mut self, ui: &mut Ui) {
        let Some(plate) = self.plate.as_mut() else { return };
        let keys = plate.board.extent();
        let frame = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), keys.h as f32 + 22.0));
        at(ui, frame, |ui| well(ui, frame.size(), None, |_| {}));
        let left = (frame.center().x - keys.w as f32 / 2.0).round() - keys.x as f32;
        let origin = pos2(left, frame.top() + 10.0 - keys.y as f32);
        show_board(ui, &mut plate.board, origin, frame);
        ui.allocate_rect(frame, Sense::hover());
    }

    fn keys_rows(&mut self, ui: &mut Ui, set: &mut Option<usize>) {
        let Some(mut plate) = self.plate.take() else { return };
        line(ui, 30.0, |ui| {
            muted(ui, &format!("Sets: {}", plate.picked()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let iso = ui.scope(|ui| checkbox(ui, &mut plate.iso, "ISO keyboard"));
                iso.response.on_hover_text(ISO_TIP);
                if iso.inner {
                    self.iso = plate.iso;
                    plate.lay_out(&self.inputs, &self.legend);
                }
                if !plate.board.picked.is_empty() && Button::new("Pick none").show(ui).clicked() {
                    plate.board.picked.clear();
                }
            });
        });
        note(ui, "Click keys above, or drag across them, to set only those.");
        let labels: Vec<&str> = plate.settings.iter().map(|s| s.label.as_str()).collect();
        let column = widest(ui, &labels) + 30.0;
        let mut pressed = None;
        for i in 0..plate.settings.len() {
            line(ui, 32.0, |ui| {
                cell(ui, column, |ui| {
                    if radio(ui, plate.shown == i, &plate.settings[i].label) {
                        plate.shown = i;
                        plate.show_values(&self.inputs, &self.legend);
                    }
                });
                let room = (ui.available_width() - SET_WIDTH).max(80.0);
                per_key_value(ui, &mut plate.settings[i], room);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Button::new("Set").min_width(SET_WIDTH - 12.0).show(ui).clicked() {
                        pressed = Some(i);
                    }
                });
            });
        }
        if let Some(i) = pressed {
            *set = Some(plate.write(i, &mut self.inputs, &self.legend));
        }
        self.plate = Some(plate);
    }

    fn about(&mut self, ui: &mut Ui) {
        let Detail::Settings { warning, untested, can_read, .. } = self.detail.clone() else { return };
        note(ui, &warning);
        if self.guided.is_none() {
            let test = if untested { Button::new(TEST).primary() } else { Button::new(TEST) };
            if test.show(ui).on_hover_text(TEST_TIP).clicked() {
                self.start_check();
            }
            if untested {
                note(ui, FIRST_TO_TEST);
            }
        }
        if can_read && Button::new("Read battery and status").show(ui).clicked() {
            self.read_status();
        }
        if !self.readout.is_empty() {
            note(ui, &self.readout.clone());
        }
        if Button::new("Report how it went").show(ui).on_hover_text(REPORT_TIP).clicked() {
            self.send_report();
        }
    }

    pub(super) fn tab_bottom(&mut self, ui: &mut Ui, kind: &str) {
        if !matches!(self.detail, Detail::Settings { can_save: true, .. }) {
            status(ui, &self.status);
            return;
        }
        let save = format!("Save to {kind}");
        if bottom_row(ui, &self.status, [Button::new(&save).primary()])[0] {
            self.save();
        }
    }

    fn list(&mut self, ui: &mut Ui) {
        if self.found.is_empty() {
            muted(ui, "No SteelSeries devices found.");
        }
        let width = ui.available_width();
        for found in self.found.clone() {
            let name = name_of(&found);
            let id = found.get("id").map(steelmc_common::Json::py_str).unwrap_or_default();
            let (_, rect) = ui.allocate_space(vec2(width, 30.0));
            if Button::new(&name).show_in(ui, rect).on_hover_text(id).clicked() {
                self.show_device(Some(found.clone()));
            }
            note(ui, &self.support_note(&found));
        }
    }

    fn detail(&mut self, ui: &mut Ui) {
        match self.detail.clone() {
            Detail::Nothing => muted(ui, "Pick a device on the left."),
            Detail::Elsewhere { title, note: text } => {
                heading(ui, &title);
                muted(ui, &text);
            }
            Detail::Unsupported { title } => {
                heading(ui, &title);
                note(ui, "This one isn't supported yet. Ask for it: the report says what's needed to add it.");
                if Button::new("Ask for it").show(ui).on_hover_text(REPORT_TIP).clicked() {
                    self.send_report();
                }
            }
            Detail::Settings { title, .. } if self.guided.is_some() => self.check_panel(ui, &title),
            Detail::Settings { title, warning, untested, can_read, can_save, .. } => {
                heading(ui, &title);
                note(ui, &warning);
                if untested {
                    self.ask_for_a_test(ui);
                }
                note(ui, &self.readout.clone());
                if can_read && Button::new("Read battery and status").show(ui).clicked() {
                    self.read_status();
                }
                let above_buttons = Rect::from_min_max(ui.cursor().min, ui.max_rect().max - vec2(0.0, 38.0));
                at(ui, above_buttons, |ui| self.all_settings(ui));
                self.report_row(ui, untested, can_save);
            }
        }
    }

    fn section(&mut self, ui: &mut Ui, section: Section, set: &mut Option<usize>) {
        let on_the_picture = |i: &usize| self.plate.as_ref().is_some_and(|p| p.settings.iter().any(|s| s.index == *i));
        let rows = (0..self.inputs.len()).filter(|&i| self.inputs[i].section == section);
        let rows: Vec<usize> = rows.filter(|i| self.only.is_none() || !on_the_picture(i)).collect();
        let named_by_title = matches!(rows[..], [one] if self.inputs[one].control.is_tall());
        line(ui, 30.0, |ui| {
            heading(ui, section.title());
            if named_by_title {
                set_button(ui, &self.inputs[rows[0]], rows[0], set);
            }
        });
        if section == Section::Keys && self.only.is_some() {
            self.keys_rows(ui, set);
        }
        let under =
            |ui: &Ui, setting: &Setting| setting.control.is_tall() || label_width(ui, setting) > most_beside(ui);
        let beside = rows.iter().map(|&i| &self.inputs[i]).filter(|s| !under(ui, s));
        let labels = beside.map(|s| label_width(ui, s)).fold(0.0, f32::max);
        for i in rows {
            let setting = &mut self.inputs[i];
            if under(ui, setting) {
                if !named_by_title {
                    line(ui, 32.0, |ui| {
                        let room = ui.available_width() - SET_WIDTH;
                        let place = Rect::from_min_size(ui.max_rect().min, vec2(room, 32.0));
                        let place = UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center));
                        let whole = setting.label.clone();
                        ui.scope_builder(place, |ui| elided(ui, &setting.shown_label())).response.on_hover_text(whole);
                        set_button(ui, setting, i, set);
                    });
                }
                let width = ui.available_width();
                ui.push_id(i, |ui| field_for(ui, setting, width));
            } else {
                line(ui, 32.0, |ui| {
                    cell(ui, labels, |ui| muted(ui, &setting.shown_label()));
                    let field = ui.available_width() - SET_WIDTH;
                    let row = Layout::left_to_right(Align::Center);
                    ui.allocate_ui_with_layout(vec2(field, 32.0), row, |ui| {
                        ui.push_id(i, |ui| field_for(ui, setting, field));
                    });
                    set_button(ui, setting, i, set);
                });
            }
            if setting.forgotten {
                self.keep_row(ui);
            }
        }
    }

    fn keep_row(&mut self, ui: &mut Ui) {
        let mut on = self.kept.unwrap_or(false);
        let shown = ui.add_enabled_ui(self.kept.is_some(), |ui| checkbox(ui, &mut on, KEEP));
        shown.response.on_hover_text(KEEP_TIP);
        if shown.inner {
            self.keep(on);
        }
    }

    fn sections(&mut self, ui: &mut Ui, sections: &[Section], set: &mut Option<usize>) {
        ScrollArea::vertical().id_salt(sections.first().map(|s| s.title())).auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            for section in sections {
                let width = ui.available_width();
                well(ui, vec2(width, 0.0), None, |ui| self.section(ui, *section, set));
            }
        });
    }

    fn all_settings(&mut self, ui: &mut Ui) {
        let [main, beside] = columns(|section| self.inputs.iter().any(|s| s.section == section));
        let area = ui.max_rect();
        let main_weight = if self.plate.is_some() { 1.3 } else { 1.0 };
        let weights: &[f32] = if beside.is_empty() { &[1.0] } else { &[main_weight, 1.0] };
        let places = split(ui, weights, 10.0, area.bottom() - ui.cursor().top());
        let mut set = None;
        for (place, sections) in places.into_iter().zip([main, beside]) {
            at(ui, place, |ui| self.sections(ui, &sections, &mut set));
        }
        if let Some(i) = set {
            self.apply(i);
        }
    }

    fn ask_for_a_test(&mut self, ui: &mut Ui) {
        line(ui, 30.0, |ui| {
            if Button::new(TEST).primary().show(ui).on_hover_text(TEST_TIP).clicked() {
                self.start_check();
            }
            muted(ui, FIRST_TO_TEST);
        });
    }

    fn report_row(&mut self, ui: &mut Ui, untested: bool, can_save: bool) {
        let area = ui.max_rect();
        let row = Rect::from_min_max(pos2(area.left(), area.bottom() - 30.0), area.max);
        at(ui, row, |ui| {
            ui.horizontal(|ui| {
                if Button::new("Report how it went").show(ui).on_hover_text(REPORT_TIP).clicked() {
                    self.send_report();
                }
                if !untested && Button::new(TEST).show(ui).on_hover_text(TEST_TIP).clicked() {
                    self.start_check();
                }
                if can_save {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Button::new("Save to device").primary().show(ui).clicked() {
                            self.save();
                        }
                    });
                }
            });
        });
    }
}

const SET_WIDTH: f32 = 72.0;
const MOST_IN_A_LIST: usize = 8;

fn per_key_value(ui: &mut Ui, setting: &mut PerKey, width: f32) {
    if setting.is_color() {
        if let Some(picked) = swatch(ui, &setting.value, "Pick a colour") {
            setting.value = picked;
        }
        return;
    }
    let mut choice = Choice::new(setting.choices.iter().map(|value| (value.clone(), value.clone())));
    choice.pick(&setting.value);
    if setting.choices.len() <= MOST_IN_A_LIST {
        combo(ui, &mut choice, true, Some(width));
    } else {
        let mut at = choice.index.unwrap_or(0) as i64;
        slider(ui, &mut at, 0..=setting.choices.len() as i64 - 1, false, width - 40.0);
        choice.index = usize::try_from(at).ok();
        label(ui, choice.text());
    }
    if let Some(value) = choice.value() {
        setting.value.clone_from(value);
    }
}

fn most_beside(ui: &Ui) -> f32 {
    ui.available_width() * 0.52
}

fn label_width(ui: &Ui, setting: &Setting) -> f32 {
    text_width(ui, &setting.shown_label(), &crate::theme::body_font()) + 8.0
}

fn set_button(ui: &mut Ui, setting: &Setting, index: usize, set: &mut Option<usize>) {
    let text = if matches!(setting.input, Input::Action) { "Do it" } else { "Set" };
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if Button::new(text).min_width(SET_WIDTH - 12.0).show(ui).clicked() {
            *set = Some(index);
        }
    });
}

fn elided(ui: &mut Ui, text: &str) {
    let text = RichText::new(text).font(crate::theme::body_font()).color(crate::theme::MUTED);
    ui.add(Label::new(text).truncate());
}

fn field_for(ui: &mut Ui, setting: &mut Setting, width: f32) {
    if let Input::Text { text, placeholder } | Input::Editable { text, placeholder, .. } = &mut setting.input {
        if controls::show(ui, &setting.control, text, placeholder) {
            return;
        }
    }
    match &mut setting.input {
        Input::Choice(choice) => {
            combo(ui, choice, true, Some(width));
        }
        Input::Number { value, min, max, step } => {
            let spec = Spin { min: *min as f64, max: *max as f64, step: *step as f64, decimals: 0, suffix: "" };
            spin_int(ui, value, &spec, Some(width));
        }
        Input::Text { text, placeholder } => {
            line_edit(ui, text, placeholder, Some(width));
        }
        Input::Editable { text, items, placeholder, tip } => {
            let presets: Vec<&str> = items.iter().map(String::as_str).collect();
            let response = editable(ui, text, &presets, placeholder, width);
            if !tip.is_empty() {
                response.on_hover_text(tip.as_str());
            }
        }
        Input::Action => {
            ui.add_space(width);
        }
    }
}
