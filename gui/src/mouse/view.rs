use super::{KEY_PRESETS, MousePage, SIDE_GRID, TOP_BUTTONS};
use crate::layout::{Devices, at, bottom_row, header, page_rect, rows};
use crate::widgets::button::Button;
use crate::widgets::cap::{battery_meter, keycap};
use crate::widgets::check::{checkbox, radio};
use crate::widgets::choice::combo;
use crate::widgets::number::{Spin, slider, spin_int};
use crate::widgets::panel::{cell, heading, label, line, muted, split, well, widest};
use crate::widgets::swatch::swatch;
use eframe::egui::{Rect, Ui, vec2};

const EDITOR_HEIGHT: f32 = 122.0;
pub const SETUPS_TIP: &str = "Save how the mouse is set under a name, and pick which app gets which";

impl MousePage {
    pub fn show(&mut self, ui: &mut Ui, devices: &mut Devices) {
        if let Some(()) = crate::ask::dialog(ui.ctx(), &mut self.asking) {
            self.save_now();
        }
        let area = page_rect(ui);
        let (top, body, bottom) = rows(area);
        at(ui, top, |ui| self.header(ui, devices));
        at(ui, body, |ui| ui.add_enabled_ui(self.content, |ui| self.body(ui)));
        at(ui, bottom, |ui| self.bottom(ui));
    }

    fn header(&mut self, ui: &mut Ui, devices: &mut Devices) {
        let retry = self.retry;
        let clicked = header(ui, Some(devices), (&self.connection, &self.firmware), retry, |ui| {
            battery_meter(ui, self.meter.0, self.meter.1, &self.meter.2);
            label(ui, &self.battery);
            if Button::new("Setups\u{2026}").show(ui).on_hover_text(SETUPS_TIP).clicked() {
                self.setups_asked = true;
            }
        });
        if clicked {
            self.refresh();
        }
    }

    fn body(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let columns = split(ui, &[5.0, 4.0], 10.0, rect.height());
        at(ui, columns[0], |ui| self.buttons(ui));
        at(ui, columns[1], |ui| self.settings(ui));
    }

    fn bottom(&mut self, ui: &mut Ui) {
        let save = Button::new("Save to mouse").primary().enabled(self.save_enabled);
        let undo = Button::new("Undo changes").enabled(self.undo_enabled);
        let [save_clicked, undo_clicked] = bottom_row(ui, &self.status, [save, undo]);
        if save_clicked {
            self.save();
        }
        if undo_clicked {
            self.undo();
        }
    }

    fn buttons(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let grids = r.height() - EDITOR_HEIGHT - 16.0;
        let side = Rect::from_min_size(r.min, vec2(r.width(), (grids * 0.6).floor()));
        let top = Rect::from_min_size(side.left_bottom() + vec2(0.0, 8.0), vec2(r.width(), (grids * 0.4).floor()));
        let editor = Rect::from_min_size(top.left_bottom() + vec2(0.0, 8.0), vec2(r.width(), EDITOR_HEIGHT));
        let side_names: Vec<&str> = SIDE_GRID.iter().flatten().copied().collect();
        at(ui, side, |ui| self.cap_grid(ui, side.size(), "Side buttons", &side_names, 3));
        at(ui, top, |ui| self.cap_grid(ui, top.size(), "Top and wheel", &TOP_BUTTONS, 4));
        at(ui, editor, |ui| self.editor(ui, editor.width()));
    }

    fn cap_grid(&mut self, ui: &mut Ui, size: eframe::egui::Vec2, title: &str, names: &[&str], columns: usize) {
        well(ui, size, None, |ui| {
            muted(ui, title);
            let area = ui.available_rect_before_wrap();
            let rows = names.len().div_ceil(columns);
            let (w, h) = (
                (area.width() - 5.0 * (columns - 1) as f32) / columns as f32,
                (area.height() - 5.0 * (rows - 1) as f32) / rows as f32,
            );
            for (i, name) in names.iter().enumerate() {
                let (row, column) = ((i / columns) as f32, (i % columns) as f32);
                let rect = Rect::from_min_size(area.min + vec2(column * (w + 5.0), row * (h + 5.0)), vec2(w, h));
                let rect = crate::widgets::paint::snap(rect);
                let picked = self.selected.as_deref() == Some(*name);
                if keycap(ui, rect, self.cap(name), picked).clicked() {
                    self.select_button(name);
                }
            }
            ui.allocate_rect(area, eframe::egui::Sense::hover());
        });
    }

    fn editor(&mut self, ui: &mut Ui, width: f32) {
        well(ui, vec2(width, EDITOR_HEIGHT), None, |ui| {
            heading(ui, &self.editing);
            crate::pick::picker(ui, &mut self.picker, &KEY_PRESETS);
            line(ui, 30.0, |ui| {
                ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                    if Button::new(&self.bind_text).enabled(self.bind_enabled).show(ui).clicked() {
                        self.bind();
                    }
                    if Button::new("Reset to default").enabled(self.default_enabled).show(ui).clicked() {
                        self.reset_button();
                    }
                });
            });
        });
    }

    fn settings(&mut self, ui: &mut Ui) {
        let width = ui.max_rect().width();
        ui.spacing_mut().item_spacing.y = 10.0;
        well(ui, vec2(width, 0.0), Some("Sensitivity"), |ui| self.sensitivity(ui));
        well(ui, vec2(width, 0.0), Some("Power"), |ui| self.power(ui));
        well(ui, vec2(width, 0.0), Some("Lighting"), |ui| self.lighting(ui));
    }

    fn sensitivity(&mut self, ui: &mut Ui) {
        let top = aerox::protocol::DPI_LEVELS.len() as f64 * 100.0;
        let dpi = Spin { min: 100.0, max: top, step: 100.0, decimals: 0, suffix: " DPI" };
        let column = widest(ui, &["Stage 5"]) + 19.0 + 8.0;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for i in 0..5 {
                ui.add_enabled_ui(self.stage_used[i], |ui| {
                    line(ui, 34.0, |ui| {
                        cell(ui, column, |ui| {
                            if radio(ui, self.stage_checked == Some(i), &format!("Stage {}", i + 1)) {
                                self.stage_picked(i);
                            }
                        });
                        let width = ui.available_width();
                        if spin_int(ui, &mut self.stages[i], &dpi, Some(width)) {
                            self.dpi_changed();
                        }
                    });
                });
            }
        });
        line(ui, 31.0, |ui| {
            muted(ui, "Cycle through");
            if combo(ui, &mut self.stage_count, true, None) {
                self.count_changed();
            }
        });
        line(ui, 31.0, |ui| {
            muted(ui, "Polling rate");
            if combo(ui, &mut self.polling, true, None) {
                self.polling_changed();
            }
        });
    }

    fn power(&mut self, ui: &mut Ui) {
        line(ui, 31.0, |ui| {
            muted(ui, "Sleep after");
            if combo(ui, &mut self.sleep, true, None) {
                self.sleep_changed();
            }
        });
        if checkbox(ui, &mut self.low_power, "Low power sensor mode") {
            self.low_power_changed();
        }
    }

    fn lighting(&mut self, ui: &mut Ui) {
        let column = widest(ui, &["Brightness", "Dim to", "Dim after"]) + 8.0;
        let mut changed = false;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (text, value) in [("Brightness", &mut self.brightness), ("Dim to", &mut self.idle_brightness)] {
                line(ui, 18.0, |ui| {
                    cell(ui, column, |ui| muted(ui, text));
                    let length = ui.available_width();
                    changed |= slider(ui, value, 0..=15, false, length).changed();
                });
            }
            line(ui, 31.0, |ui| {
                cell(ui, column, |ui| muted(ui, "Dim after"));
                changed |= combo(ui, &mut self.idle_timeout, true, None);
            });
        });
        changed |= checkbox(ui, &mut self.smart, "Smart lighting");
        if changed {
            self.lighting_changed();
        }
        self.reactive_row(ui);
        self.zones_row(ui);
        muted(ui, "Zone colours are temporary and can't be saved.");
    }

    fn reactive_row(&mut self, ui: &mut Ui) {
        line(ui, 24.0, |ui| {
            let mut changed = checkbox(ui, &mut self.reactive, "Flash on click");
            if let Some(color) = swatch(ui, &self.reactive_color, "") {
                self.reactive_color = color;
                changed = true;
            }
            changed |= checkbox(ui, &mut self.reactive_random, "Random colour");
            if changed {
                self.reactive_changed();
            }
        });
    }

    fn zones_row(&mut self, ui: &mut Ui) {
        line(ui, 30.0, |ui| {
            muted(ui, "Zone colours");
            for zone in 0..3 {
                if let Some(color) = swatch(ui, &self.zones[zone].clone(), &format!("Zone {}", zone + 1)) {
                    self.zone_picked(zone, &color);
                }
            }
            if Button::new("Clear").show(ui).clicked() {
                self.clear_zone_colors();
            }
        });
    }
}
