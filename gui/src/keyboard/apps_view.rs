use super::KeyboardPage;
use super::apps::{AppRow, Apps, AppsAction, Row};
use crate::layout::at;
use crate::theme::CHASSIS;
use crate::widgets::button::Button;
use crate::widgets::choice::combo;
use crate::widgets::edit::{entered, line_edit};
use crate::widgets::panel::{Status, heading, label, line, muted, note, split, status, well};
use eframe::egui::{
    Align, CentralPanel, Context, Frame, Layout, Rect, ScrollArea, Sense, Ui, ViewportBuilder, ViewportId, vec2,
};

const COLUMNS: [f32; 4] = [4.5, 4.5, 8.0, 2.0];
const ROW_HEIGHT: f32 = 31.0;
const BELOW_ROWS: f32 = 156.0;

impl KeyboardPage {
    pub fn show_apps(&mut self, ctx: &Context) {
        if !self.apps.as_ref().is_some_and(|a| a.shown) {
            return;
        }
        let builder = ViewportBuilder::default()
            .with_title("Switch by app")
            .with_app_id(crate::APP_ID)
            .with_inner_size([860.0, 560.0]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("apps"), builder, |ctx, _| {
            let mut actions = Vec::new();
            CentralPanel::default().frame(Frame::new().fill(CHASSIS)).show(ctx, |ui| {
                if let Some(apps) = self.apps.as_mut() {
                    window(ui, apps, &mut actions);
                }
            });
            for action in actions {
                self.apps_action(action);
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                if let Some(apps) = self.apps.as_mut() {
                    apps.shown = false;
                }
            }
        });
    }
}

pub fn window(ui: &mut Ui, apps: &mut Apps, actions: &mut Vec<AppsAction>) {
    let area = ui.max_rect().shrink2(vec2(14.0, 12.0));
    at(ui, area, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        line(ui, 30.0, |ui| {
            heading(ui, "Switch by app");
            muted(ui, apps.state());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| turn_on_or_off(ui, apps, actions));
        });
        note(ui, "The keyboard's setup and lighting change by themselves when an app comes to the front.");
        let rows = Rect::from_min_max(ui.cursor().min, area.max - vec2(0.0, 34.0));
        at(ui, rows, |ui| {
            ui.add_enabled_ui(apps.unreadable.is_none(), |ui| {
                well(ui, rows.size(), None, |ui| {
                    let height = ui.available_height() - BELOW_ROWS;
                    app_rows(ui, apps, height, actions);
                    others_row(ui, apps, actions);
                    add_row(ui, apps, actions);
                });
            });
        });
        let bottom = Rect::from_min_max(rows.left_bottom() + vec2(0.0, 8.0), area.max);
        at(ui, bottom, |ui| status(ui, &shown_status(apps)));
    });
}

fn turn_on_or_off(ui: &mut Ui, apps: &Apps, actions: &mut Vec<AppsAction>) {
    if apps.running {
        if Button::new("Turn off").show(ui).clicked() {
            actions.push(AppsAction::TurnOff);
        }
    } else if Button::new("Turn on").primary().enabled(apps.can_turn_on()).show(ui).clicked() {
        actions.push(AppsAction::TurnOn);
    }
}

fn shown_status(apps: &Apps) -> Status {
    match apps.unreadable.as_ref().or(apps.windows_hidden.as_ref()) {
        Some(why) => Status { text: why.clone(), kind: "bad".to_owned() },
        None => apps.status.clone(),
    }
}

fn app_rows(ui: &mut Ui, apps: &mut Apps, height: f32, actions: &mut Vec<AppsAction>) {
    let columns = split(ui, &COLUMNS, 10.0, 18.0);
    for (rect, title) in columns.iter().zip(["App", "Setup", "Lighting", ""]) {
        at(ui, *rect, |ui| muted(ui, title));
    }
    ui.allocate_rect(columns[0].union(columns[3]), Sense::hover());
    ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink(false).show(ui, |ui| {
        if apps.rows.is_empty() {
            note(ui, "None yet. Open the app or game, then pick it below.");
        }
        for (i, row) in apps.rows.iter_mut().enumerate() {
            show_row(ui, row, &Row::App(i), actions);
        }
    });
}

fn show_row(ui: &mut Ui, row: &mut AppRow, which: &Row, actions: &mut Vec<AppsAction>) {
    let columns = split(ui, &COLUMNS, 10.0, ROW_HEIGHT);
    at(ui, columns[0], |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(columns[0]));
        let named = ui.scope(|ui| line(ui, ROW_HEIGHT, |ui| label(ui, &row.name)));
        if !row.tip.is_empty() {
            named.response.on_hover_text(&row.tip);
        }
    });
    at(ui, columns[1], |ui| {
        if combo(ui, &mut row.setup, true, Some(columns[1].width())) {
            actions.push(AppsAction::Setup(which.clone(), row.setup.value().cloned().flatten()));
        }
    });
    at(ui, columns[2], |ui| {
        if combo(ui, &mut row.lights, true, Some(columns[2].width())) {
            actions.push(AppsAction::Lights(which.clone(), row.lights.value().cloned().unwrap_or_default()));
        }
    });
    if let Row::App(i) = which {
        at(ui, columns[3], |ui| {
            if Button::new("Remove").show(ui).clicked() {
                actions.push(AppsAction::Remove(*i));
            }
        });
    }
    ui.allocate_rect(columns[0].union(columns[3]), Sense::hover());
}

fn others_row(ui: &mut Ui, apps: &mut Apps, actions: &mut Vec<AppsAction>) {
    "Every other app".clone_into(&mut apps.others.name);
    show_row(ui, &mut apps.others, &Row::Others, actions);
    if apps.setup_sticks() {
        note(ui, "Pick a setup for every other app too, or the keys keep the one the last app gave them.");
    }
}

fn add_row(ui: &mut Ui, apps: &mut Apps, actions: &mut Vec<AppsAction>) {
    line(ui, ROW_HEIGHT, |ui| {
        let (again, add) = (Button::new("Look again"), Button::new("Add"));
        let width = (ui.available_width() - again.width(ui) - add.width(ui) - 24.0) / 2.0;
        if combo(ui, &mut apps.pick, true, Some(width)) {
            actions.extend(apps.pick.value().copied().flatten().map(AppsAction::Add));
        }
        if again.show(ui).on_hover_text("List the apps that are open now").clicked() {
            actions.push(AppsAction::LookAgain);
        }
        let field = line_edit(ui, &mut apps.title, "or a part of its window's title", Some(width));
        if entered(ui, &field) | add.show(ui).clicked() {
            actions.push(AppsAction::AddTitle);
        }
    });
}
