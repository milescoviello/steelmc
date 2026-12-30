use super::{Action, MouseSetups, Row, app_label};
use crate::layout::at;
use crate::theme::CHASSIS;
use crate::widgets::button::Button;
use crate::widgets::choice::combo;
use crate::widgets::edit::{entered, line_edit};
use crate::widgets::panel::{Status, heading, label, line, muted, note, split, status, well};
use eframe::egui::{
    Align, CentralPanel, Context, Frame, Layout, Rect, ScrollArea, Sense, Ui, ViewportBuilder, ViewportId, vec2,
};

const ROW: f32 = 31.0;
const BELOW_ROWS: f32 = 116.0;

impl MouseSetups {
    pub fn show(&mut self, ctx: &Context) {
        self.pump();
        if !self.shown {
            return;
        }
        let builder = ViewportBuilder::default()
            .with_title("Mouse setups")
            .with_app_id(crate::APP_ID)
            .with_inner_size([860.0, 520.0]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("mouse setups"), builder, |ctx, _| {
            let mut actions = Vec::new();
            CentralPanel::default().frame(Frame::new().fill(CHASSIS)).show(ctx, |ui| window(ui, self, &mut actions));
            for action in actions {
                self.action(action);
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                self.shown = false;
            }
        });
    }
}

pub fn window(ui: &mut Ui, page: &mut MouseSetups, actions: &mut Vec<Action>) {
    let area = ui.max_rect().shrink2(vec2(14.0, 12.0));
    at(ui, area, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        line(ui, 30.0, |ui| {
            heading(ui, "Setups");
            muted(ui, &page.mouse);
        });
        let rows = Rect::from_min_max(ui.cursor().min, area.max - vec2(0.0, 34.0));
        at(ui, rows, |ui| {
            ui.add_enabled_ui(!page.unreadable, |ui| {
                let columns = split(ui, &[3.0, 5.0], 10.0, rows.height());
                at(ui, columns[0], |ui| {
                    well(ui, columns[0].size(), Some("Saved setups"), |ui| saved(ui, page, actions));
                });
                at(ui, columns[1], |ui| well(ui, columns[1].size(), None, |ui| by_app(ui, page, actions)));
            });
        });
        let bottom = Rect::from_min_max(rows.left_bottom() + vec2(0.0, 8.0), area.max);
        let hidden = page.hidden.clone().filter(|_| page.status.kind != "bad");
        let shown = hidden.map_or(page.status.clone(), |text| Status { text, kind: "bad".to_owned() });
        at(ui, bottom, |ui| status(ui, &shown));
    });
}

fn saved(ui: &mut Ui, page: &mut MouseSetups, actions: &mut Vec<Action>) {
    let height = ui.available_height() - 78.0;
    ScrollArea::vertical().id_salt("setups").max_height(height).min_scrolled_height(height).auto_shrink(false).show(
        ui,
        |ui| {
            let names = page.setups();
            if names.is_empty() {
                note(ui, "None yet. Set the mouse the way you like it, then save that here.");
            }
            for name in names {
                line(ui, ROW, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Button::new("Delete").show(ui).clicked() {
                            actions.push(Action::Delete(name.clone()));
                        }
                        if Button::new("Use").show(ui).clicked() {
                            actions.push(Action::Use(name.clone()));
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                            label(ui, &name);
                        });
                    });
                });
            }
        },
    );
    muted(ui, "Save what's set now as");
    line(ui, ROW, |ui| {
        let save = Button::new("Save");
        let width = ui.available_width() - save.width(ui) - 8.0;
        let field = line_edit(ui, &mut page.name, "Gaming", Some(width));
        if entered(ui, &field) | save.show(ui).clicked() {
            actions.push(Action::SaveAs(page.name.clone()));
        }
    });
}

fn by_app(ui: &mut Ui, page: &mut MouseSetups, actions: &mut Vec<Action>) {
    line(ui, 30.0, |ui| {
        heading(ui, "Switch by app");
        muted(ui, if page.follows { "On" } else { "Off" });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if page.follows {
                if Button::new("Turn off").show(ui).clicked() {
                    actions.push(Action::Follow(false));
                }
            } else if Button::new("Turn on").primary().enabled(page.can_follow()).show(ui).clicked() {
                actions.push(Action::Follow(true));
            }
        });
    });
    note(ui, "The mouse gets a setup by itself when an app comes to the front.");
    let mouse = page.this_mouse();
    let height = ui.available_height() - BELOW_ROWS;
    ScrollArea::vertical().id_salt("apps").max_height(height).min_scrolled_height(height).auto_shrink(false).show(
        ui,
        |ui| {
            if mouse.apps.is_empty() {
                note(ui, "No apps yet. Open the app or game, then pick it below.");
            }
            for (i, app) in mouse.apps.iter().enumerate() {
                row(ui, page, (Row::App(i), &app_label(app)), app.setup.as_deref(), actions);
            }
        },
    );
    row(ui, page, (Row::Others, "Every other app"), mouse.otherwise.as_deref(), actions);
    if mouse.apps.iter().any(|app| app.setup.is_some()) && mouse.otherwise.is_none() {
        note(ui, "Pick one for every other app too, or the mouse keeps the last app's.");
    }
    add_row(ui, page, actions);
}

fn row(ui: &mut Ui, page: &MouseSetups, (row, name): (Row, &str), setup: Option<&str>, actions: &mut Vec<Action>) {
    let columns = split(ui, &[4.0, 4.0, 2.0], 10.0, ROW);
    at(ui, columns[0], |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(columns[0]));
        line(ui, ROW, |ui| label(ui, name));
    });
    at(ui, columns[1], |ui| {
        let mut choice = page.setup_choice(setup);
        if combo(ui, &mut choice, true, Some(columns[1].width())) {
            actions.push(Action::Setup(row, choice.value().cloned().flatten()));
        }
    });
    if let Row::App(i) = row {
        at(ui, columns[2], |ui| {
            if Button::new("Remove").show(ui).clicked() {
                actions.push(Action::Remove(i));
            }
        });
    }
    ui.allocate_rect(columns[0].union(columns[2]), Sense::hover());
}

fn add_row(ui: &mut Ui, page: &mut MouseSetups, actions: &mut Vec<Action>) {
    line(ui, ROW, |ui| {
        let (again, add) = (Button::new("Look again"), Button::new("Add"));
        let width = (ui.available_width() - again.width(ui) - add.width(ui) - 24.0) / 2.0;
        let mut open = page.apps_to_add();
        if combo(ui, &mut open, true, Some(width)) {
            actions.extend(open.value().copied().flatten().map(Action::Add));
        }
        if again.show(ui).on_hover_text("List the apps that are open now").clicked() {
            actions.push(Action::LookAgain);
        }
        let field = line_edit(ui, &mut page.title, "or part of its title", Some(width));
        if (entered(ui, &field) | add.show(ui).clicked()) && !page.title.trim().is_empty() {
            actions.push(Action::AddTitle(std::mem::take(&mut page.title)));
        }
    });
}
