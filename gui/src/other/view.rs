use super::input::{Input, Setting};
use super::{Detail, DevicesPage, name_of};
use crate::layout::{at, bottom_row, page_rect, rows_with};
use crate::widgets::button::Button;
use crate::widgets::choice::{combo, editable};
use crate::widgets::edit::line_edit;
use crate::widgets::number::{Spin, spin_int};
use crate::widgets::panel::{heading, line, muted, note, split, status, well};
use eframe::egui::{Align, Context, Layout, Rect, Ui, pos2, vec2};

const REPORT_TIP: &str = "Opens a GitHub issue in your browser with what Linux knows about this device filled in. \
                          Nothing is sent until you press Submit there.";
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
        let columns = split(ui, &[5.0, 3.0], 10.0, ui.max_rect().height());
        at(ui, columns[0], |ui| {
            well(ui, columns[0].size(), None, |ui| {
                if self.guided.is_some() { self.check_panel(ui, &title) } else { self.grid(ui) }
            });
        });
        let about = format!("About this {kind}");
        at(ui, columns[1], |ui| well(ui, columns[1].size(), Some(&about), |ui| self.about(ui)));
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
                self.grid(ui);
                self.report_row(ui, untested, can_save);
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui) {
        let font = crate::theme::body_font();
        let labels =
            self.inputs.iter().map(|s| crate::widgets::paint::text_width(ui, &s.label, &font)).fold(0.0, f32::max);
        let mut apply = None;
        ui.spacing_mut().item_spacing.y = 6.0;
        for (i, setting) in self.inputs.iter_mut().enumerate() {
            line(ui, 32.0, |ui| {
                crate::widgets::panel::cell(ui, labels + 8.0, |ui| muted(ui, &setting.label));
                let button = Button::new(if matches!(setting.input, Input::Action) { "Do it" } else { "Set" });
                let field = ui.available_width() - button.width(ui) - 8.0;
                field_for(ui, setting, field);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button.show(ui).clicked() {
                        apply = Some(i);
                    }
                });
            });
        }
        ui.spacing_mut().item_spacing.y = 8.0;
        if let Some(i) = apply {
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

fn field_for(ui: &mut Ui, setting: &mut Setting, width: f32) {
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
