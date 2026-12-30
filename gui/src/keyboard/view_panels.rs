use super::KeyboardPage;
use super::plate::{DEPTHS, WASD};
use super::screen::{HEIGHT, WIDTH};
use super::view_plate::show_screen;
use super::words::{EFFECTS, FEATURES};
use crate::layout::at;
use crate::pick::picker;
use crate::widgets::button::Button;
use crate::widgets::check::checkbox;
use crate::widgets::choice::combo;
use crate::widgets::edit::{entered, line_edit};
use crate::widgets::number::{Spin, slider, spin};
use crate::widgets::paint::text_width;
use crate::widgets::panel::{heading, label, line, muted, note, well};
use crate::widgets::swatch::swatch;
use eframe::egui::{Rect, TextureHandle, Ui, Vec2, vec2};

const TENTHS: Spin = Spin { min: 0.1, max: 4.0, step: 0.1, decimals: 1, suffix: " mm" };
const RAPID_TIP: &str = "Rapid trigger: the key fires as soon as it moves down this far from where it last turned, and \
                         lets go as soon as it moves back up this far, anywhere in its travel. No waiting for it to come \
                         back past where it fires.";

impl KeyboardPage {
    pub(super) fn left_panel(&mut self, ui: &mut Ui, size: Vec2) {
        let bold = crate::theme::bold_font();
        let widest = ["Actuation", "Bindings"].map(|t| text_width(ui, t, &bold)).into_iter().fold(0.0, f32::max) + 28.0;
        line(ui, 30.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if Button::new("Actuation").picked(self.mode == "actuation").min_width(widest).show(ui).clicked() {
                self.set_mode("actuation");
            }
            let bindings = Button::new("Bindings")
                .picked(self.mode == "bindings")
                .min_width(widest)
                .enabled(self.bindings_enabled);
            let clicked = bindings.show(ui);
            if !self.bindings_tip.is_empty() {
                clicked.clone().on_disabled_hover_text(&self.bindings_tip);
            }
            if clicked.clicked() {
                self.set_mode("bindings");
            }
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                let tip = "Keys as a game controller, axes and buttons, in a window of its own";
                if Button::new("Controller\u{2026}").show(ui).on_hover_text(tip).clicked() {
                    self.open_controller();
                }
            });
        });
        let rest = Rect::from_min_size(ui.cursor().min + vec2(0.0, 6.0), vec2(size.x, size.y - 36.0));
        at(ui, rest, |ui| {
            if self.mode == "bindings" {
                well(ui, rest.size(), None, |ui| self.bindings_panel(ui));
            } else {
                well(ui, rest.size(), None, |ui| self.actuation_panel(ui));
            }
        });
    }

    fn actuation_panel(&mut self, ui: &mut Ui) {
        heading(ui, &self.selection_label.clone());
        line(ui, 30.0, |ui| {
            let wasd = self.board.legend.labels(WASD);
            let picks: [(&str, Option<&[&str]>); 3] = [(&wasd, Some(&WASD)), ("All", None), ("None", Some(&[]))];
            for (text, names) in picks {
                if Button::new(text).show(ui).clicked() {
                    self.pick(names);
                }
            }
        });
        note(ui, "Drag across keys, or drag a box around them.");
        line(ui, 18.0, |ui| {
            muted(ui, "Fires at");
            let mut index = self.depth as i64;
            let length = ui.available_width() - 60.0;
            if slider(ui, &mut index, 0..=(DEPTHS.len() as i64 - 1), false, length).changed() {
                self.depth = index as usize;
                self.depth_shown();
            }
            label(ui, &self.depth_label());
        });
        let enabled = self.pick_enabled;
        if Button::new(&self.set_depth_text.clone()).enabled(enabled).show(ui).clicked() {
            self.apply_actuation();
        }
        line(ui, 34.0, |ui| {
            ui.scope(|ui| muted(ui, "Rapid trigger")).response.on_hover_text(RAPID_TIP);
            spin(ui, &mut self.rapid_distance, &TENTHS, None);
            if Button::new("On").enabled(enabled).show(ui).on_hover_text(RAPID_TIP).clicked() {
                self.apply_rapid(true);
            }
            if Button::new("Off").enabled(enabled).show(ui).clicked() {
                self.apply_rapid(false);
            }
        });
        self.protection_row(ui);
        self.rapid_tap_row(ui);
        note(ui, "Shading shows where a key fires, and a white dot that protection is on.");
        line(ui, 30.0, |ui| {
            if Button::new("Check switches").show(ui).clicked() {
                self.show_report("health");
            }
            if Button::new("How I type").show(ui).clicked() {
                self.show_report("profile");
            }
        });
        note(ui, &self.report.clone());
    }

    fn protection_row(&mut self, ui: &mut Ui) {
        let (known, enabled) = (self.protection_enabled, self.pick_enabled && self.protection_enabled);
        let tip = self.protection_tip.clone();
        line(ui, 34.0, |ui| {
            ui.scope(|ui| muted(ui, "Protection")).response.on_hover_text(&tip);
            ui.add_enabled_ui(known, |ui| spin(ui, &mut self.protection_deeper, &TENTHS, None));
            if Button::new("On").enabled(enabled).show(ui).on_hover_text(&tip).clicked() {
                self.apply_protection(true);
            }
            if Button::new("Off").enabled(enabled).show(ui).clicked() {
                self.apply_protection(false);
            }
        });
    }

    fn rapid_tap_row(&mut self, ui: &mut Ui) {
        line(ui, 30.0, |ui| {
            ui.add_enabled_ui(self.rapid_tap_enabled, |ui| {
                let tip = self.rapid_tap_tip.clone();
                let clicked = checkbox(ui, &mut self.rapid_tap, "Rapid tap");
                if clicked {
                    self.apply_rapid_tap();
                }
                let set = Button::new("Set pairs");
                let width = ui.available_width() - set.width(ui) - 8.0;
                let example = format!("{} {}", self.show_pair("A", "D", ""), self.show_pair("W", "S", ""));
                let field = line_edit(ui, &mut self.rapid_pairs, &example, Some(width)).on_hover_text(&tip);
                if entered(ui, &field) | set.show(ui).clicked() {
                    self.apply_rapid_tap();
                }
            });
        });
    }

    fn bindings_panel(&mut self, ui: &mut Ui) {
        heading(ui, &self.bind_title.clone());
        let width = ui.available_width();
        if combo(ui, &mut self.bind_layer, true, Some(width)) {
            self.layer_changed();
        }
        if combo(ui, &mut self.bind_other, true, Some(width)) {
            self.other_picked();
        }
        if self.deep_row {
            line(ui, 31.0, |ui| {
                muted(ui, "Deeper press starts at");
                combo(ui, &mut self.deep_depth, true, None);
                if Button::new("Set").enabled(self.deep_set_enabled).show(ui).clicked() {
                    self.apply_deep();
                }
            });
        }
        picker(ui, &mut self.bind_picker, &crate::mouse::KEY_PRESETS);
        line(ui, 30.0, |ui| {
            if Button::new("Reset to default").enabled(self.bind_apply_enabled).show(ui).clicked() {
                self.reset_binding();
            }
            if Button::new("Bind").enabled(self.bind_apply_enabled).show(ui).clicked() {
                self.apply_binding();
            }
        });
        if !self.bind_note.is_empty() {
            note(ui, &self.bind_note.clone());
        }
        self.bindings_tail(ui);
    }

    fn bindings_tail(&mut self, ui: &mut Ui) {
        let hint = "They work with no software running. They last until you unplug it, and Save to keyboard keeps them. \
                    For text, commands or macros, use Shortcuts.";
        ui.scope(|ui| note(ui, "Bindings live on the keyboard, no software needed.")).response.on_hover_text(hint);
        if Button::new("Undo binding changes").enabled(self.bind_undo_enabled).show(ui).clicked() {
            self.undo_bindings();
        }
        line(ui, 30.0, |ui| {
            if Button::new("Light up SteelSeries-layer keys").show(ui).clicked() {
                self.sync_ss_lights();
            }
            muted(ui, "glow");
            if let Some(color) =
                swatch(ui, &self.ss_color.clone(), "The colour the SteelSeries layer's keys glow in while it's held")
            {
                self.ss_color_picked(&color);
            }
        });
        heading(ui, &self.changed_title.clone());
        eframe::egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            for changed in self.changed.clone() {
                line(ui, 30.0, |ui| {
                    muted(ui, &changed.text);
                    if let Some((key, name, layer)) = &changed.remove {
                        ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                            let tip = format!("Put {name} back to what it does out of the box on this layer");
                            if Button::new("Remove").show(ui).on_hover_text(tip).clicked() {
                                self.remove_binding(key, name, layer);
                            }
                        });
                    }
                });
            }
        });
    }

    pub(super) fn screen_panel(&mut self, ui: &mut Ui, texture: &mut Option<(String, TextureHandle)>) {
        let size = vec2(WIDTH as f32 * 2.0 + 8.0, HEIGHT as f32 * 2.0 + 8.0);
        let (_, rect) = ui.allocate_space(size);
        show_screen(ui, rect, 2.0, self, texture);
        note(ui, &self.screen_state.clone());
        ui.add_enabled_ui(self.screen_enabled, |ui| {
            let width = ui.available_width();
            if combo(ui, &mut self.screen_mode, true, Some(width)) {
                self.mode_picked();
            }
            let (_, place) = ui.allocate_space(vec2(width, 30.0));
            if Button::new(&self.screen_power.clone()).show_in(ui, place).clicked() {
                self.toggle_screen();
            }
            line(ui, 30.0, |ui| {
                let show = Button::new("Show");
                let field = line_edit(
                    ui,
                    &mut self.screen_text,
                    "Show a message",
                    Some(ui.available_width() - show.width(ui) - 8.0),
                );
                if entered(ui, &field) | show.show(ui).clicked() {
                    self.send_message();
                }
            });
        });
        note(ui, "To rebind the wheel or the button under it, click it on the keyboard above.");
    }

    pub(super) fn lighting_panel(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        if combo(ui, &mut self.effect, true, Some(width)) {
            self.effect_picked();
        }
        line(ui, 24.0, |ui| {
            muted(ui, "Pressed key");
            ui.add_enabled_ui(self.effect_has_color(), |ui| {
                if let Some(color) = swatch(ui, &self.effect_color.clone(), "Colour of a pressed key") {
                    self.effect_color = color;
                }
            });
        });
        let effect_running = self.effect.value().is_some_and(|i| EFFECTS[*i].1.is_some());
        ui.add_enabled_ui(effect_running, |ui| {
            checkbox(ui, &mut self.effect_mouse, "The mouse too");
        });
        let (_, place) = ui.allocate_space(vec2(width, 30.0));
        if Button::new("Use this lighting").show_in(ui, place).clicked() {
            self.apply_effect();
        }
        if !self.lights_taken.is_empty() {
            note(ui, self.lights_taken);
        }
        heading(ui, "Features");
        for i in 0..self.features.len() {
            let (name, label, hint) = FEATURES[i];
            let mut on = self.features[i].1;
            let response = ui.scope(|ui| checkbox(ui, &mut on, label));
            response.response.on_hover_text(hint);
            if response.inner {
                self.features[i].1 = on;
                self.toggle_feature(name, on);
            }
        }
        heading(ui, "Running now");
        if self.turn_off.is_empty() {
            note(ui, &self.jobs_label.clone());
        }
        for (name, command) in self.turn_off.clone() {
            let (_, place) = ui.allocate_space(vec2(width, 30.0));
            if Button::new(&format!("Turn off {name}")).show_in(ui, place).on_hover_text(command).clicked() {
                self.stop_job(&name);
            }
        }
    }

    pub(super) fn setups_panel(&mut self, ui: &mut Ui) {
        line(ui, 31.0, |ui| {
            let used = Button::new("Use");
            let width = ui.available_width() - used.width(ui) - 8.0;
            combo(ui, &mut self.preset, true, Some(width));
            if used.show(ui).clicked() {
                self.use_preset();
            }
        });
        line(ui, 30.0, |ui| {
            if Button::new("Save as new").show(ui).clicked() {
                self.save_preset();
            }
            if Button::new("Delete").show(ui).clicked() {
                self.delete_preset();
            }
        });
        let (_, place) = ui.allocate_space(vec2(ui.available_width(), 30.0));
        let tip = "Change the setup and lighting by themselves when an app comes to the front";
        let by_app = Button::new("Switch by app\u{2026}").picked(self.apps_on);
        if by_app.show_in(ui, place).on_hover_text(tip).clicked() {
            self.open_apps();
        }
        self.shortcuts_part(ui);
    }

    fn shortcuts_part(&mut self, ui: &mut Ui) {
        heading(ui, "Shortcuts");
        note(
            ui,
            "Hold the SteelSeries key and press another key, or pick the SteelSeries key itself for a quick tap. Red keys \
             are the keyboard's own.",
        );
        label(ui, &self.shortcut_key.clone());
        let width = ui.available_width();
        combo(ui, &mut self.shortcut_kind, true, Some(width));
        let placeholder = self.shortcut_placeholder();
        if !placeholder.is_empty() {
            line_edit(ui, &mut self.shortcut_value, placeholder, Some(width));
        }
        line(ui, 30.0, |ui| {
            if Button::new("Save shortcut").enabled(self.shortcut_save_enabled).show(ui).clicked() {
                self.save_shortcut();
            }
            if Button::new("Remove").enabled(self.shortcut_remove_enabled).show(ui).clicked() {
                self.remove_shortcut();
            }
        });
        note(ui, &self.shortcut_list.clone());
    }
}
