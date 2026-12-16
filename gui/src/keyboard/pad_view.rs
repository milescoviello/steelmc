//! The Controller window on screen: the keyboard to pick keys on, what they can be, the setup as it is, and how it
//! responds.

use super::KeyboardPage;
use super::controller::controller_label;
use super::pad::{CLEAR_ALL, CURVE, DEADZONE, EVERY_KEY, FULL, LAYOUTS, Pad, PadAction};
use super::plate::key_label;
use super::view_plate::{plate_size, show_board};
use crate::layout::at;
use crate::theme::CHASSIS;
use crate::widgets::button::Button;
use crate::widgets::check::checkbox;
use crate::widgets::choice::combo;
use crate::widgets::number::spin;
use crate::widgets::panel::{heading, line, muted, split, status, well};
use crate::widgets::swatch::swatch;
use eframe::egui::{
    CentralPanel, Context, Frame, Rect, ScrollArea, TextEdit, Ui, ViewportBuilder, ViewportId, pos2, vec2,
};

/// What the picked keys can be, grouped as on a pad.
const ROLE_GROUPS: [(&str, &[(&str, &str)]); 8] = [
    ("Left stick", &[("\u{2191}", "ly-"), ("\u{2193}", "ly+"), ("\u{2190}", "lx-"), ("\u{2192}", "lx+")]),
    ("Right stick", &[("\u{2191}", "ry-"), ("\u{2193}", "ry+"), ("\u{2190}", "rx-"), ("\u{2192}", "rx+")]),
    ("Triggers", &[("LT", "lt"), ("RT", "rt")]),
    ("Bumpers", &[("LB", "lb"), ("RB", "rb")]),
    ("Buttons", &[("A", "a"), ("B", "b"), ("X", "x"), ("Y", "y")]),
    ("Stick clicks", &[("L3", "ls"), ("R3", "rs")]),
    (
        "D-pad",
        &[("\u{2191}", "dpad-up"), ("\u{2193}", "dpad-down"), ("\u{2190}", "dpad-left"), ("\u{2192}", "dpad-right")],
    ),
    ("Menu", &[("Back", "back"), ("Start", "start"), ("Guide", "guide")]),
];
const RULES_TIP: &str = "One KEY=OUTPUT per line, as apex-analog map takes them. Outputs: lx- lx+ ly- ly+ rx- rx+ ry- ry+, \
                         lt rt, a b x y lb rb ls rs back start guide, dpad-up dpad-down dpad-left dpad-right, axis:1 to \
                         axis:64, and axis:N+ with axis:N- for two keys sharing one. # starts a comment.";

impl KeyboardPage {
    /// The Controller window, while it's open.
    pub fn show_controller(&mut self, ctx: &Context) {
        if !self.pad.as_ref().is_some_and(|p| p.shown) {
            return;
        }
        let builder = ViewportBuilder::default().with_title("Controller").with_inner_size([1100.0, 860.0]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("controller"), builder, |ctx, _| {
            let mut actions = Vec::new();
            CentralPanel::default().frame(Frame::new().fill(CHASSIS)).show(ctx, |ui| {
                if let Some(pad) = self.pad.as_mut() {
                    window(ui, pad, &mut actions);
                }
            });
            for action in actions {
                self.pad_action(action);
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                if let Some(pad) = self.pad.as_mut() {
                    pad.shown = false;
                }
            }
        });
    }
}

/// The window's contents filling `ui`; what was pressed goes in `actions`.
pub fn window(ui: &mut Ui, pad: &mut Pad, actions: &mut Vec<PadAction>) {
    let r = ui.max_rect();
    let area = Rect::from_min_max(r.min + vec2(14.0, 12.0), r.max - vec2(14.0, 12.0));
    at(ui, area, |ui| {
        line(ui, 30.0, |ui| {
            heading(ui, "Controller");
            muted(ui, &pad.state);
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                if Button::new(&pad.run_text.clone()).primary().enabled(pad.run_enabled).show(ui).clicked() {
                    actions.push(PadAction::Run);
                }
            });
        });
        let size = plate_size();
        let around = Rect::from_min_size(ui.cursor().min, vec2(area.width(), size.y));
        let origin = pos2((around.center().x - size.x / 2.0).round(), around.top());
        if show_board(ui, &mut pad.board, origin, around) {
            pad.selection_changed();
        }
        ui.allocate_rect(around, eframe::egui::Sense::hover());
        let rest =
            Rect::from_min_max(pos2(area.left(), around.bottom() + 10.0), pos2(area.right(), area.bottom() - 28.0));
        at(ui, rest, |ui| {
            let columns = split(ui, &[3.0, 3.0, 3.0], 10.0, rest.height());
            at(ui, columns[0], |ui| well(ui, columns[0].size(), None, |ui| roles(ui, pad, actions)));
            at(ui, columns[1], |ui| well(ui, columns[1].size(), Some("Setup"), |ui| setup(ui, pad, actions)));
            at(ui, columns[2], |ui| well(ui, columns[2].size(), Some("Settings"), |ui| settings(ui, pad, actions)));
        });
        let bottom = Rect::from_min_max(pos2(area.left(), area.bottom() - 20.0), area.max);
        at(ui, bottom, |ui| status(ui, &pad.status));
    });
}

fn roles(ui: &mut Ui, pad: &mut Pad, actions: &mut Vec<PadAction>) {
    heading(ui, &pad.picked_label.clone());
    let label = 90.0;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (group, items) in ROLE_GROUPS {
            line(ui, 30.0, |ui| {
                crate::widgets::panel::cell(ui, label, |ui| muted(ui, group));
                for (text, out) in items {
                    let analog = ["lx", "ly", "rx", "ry", "lt", "rt"].iter().any(|p| out.starts_with(p));
                    let tip = format!(
                        "The picked keys act as {}{}",
                        controller_label(out),
                        if analog { ", by how far they're pressed" } else { "" }
                    );
                    let button = Button::new(text).min_width(52.0).enabled(pad.roles_enabled);
                    if button.show(ui).on_hover_text(tip).clicked() {
                        actions.push(PadAction::Role((*out).to_owned()));
                    }
                }
            });
        }
    });
    muted(ui, "Axes");
    line(ui, 30.0, |ui| {
        let own =
            "Each picked key gets an axis of its own: 0 at rest, full at the bottom. Eight axes to a virtual device.";
        if Button::new("An axis each").enabled(pad.roles_enabled).show(ui).on_hover_text(own).clicked() {
            actions.push(PadAction::OwnAxes);
        }
        let shared = "Pick two keys. The axis rests in the middle: the upper key on the keyboard moves it up, the other \
                      one down, each by how far it's pressed.";
        if Button::new("Two keys, one axis").enabled(pad.shared_enabled).show(ui).on_hover_text(shared).clicked() {
            actions.push(PadAction::SharedAxis);
        }
    });
    let again = Button::new("Type normally").enabled(pad.type_again_enabled);
    if again.show(ui).on_hover_text("The picked keys leave the controller and type again").clicked() {
        actions.push(PadAction::TypeAgain);
    }
}

fn setup(ui: &mut Ui, pad: &mut Pad, actions: &mut Vec<PadAction>) {
    muted(ui, "Quick setups");
    let names: Vec<&str> = LAYOUTS.iter().map(|(n, _)| *n).chain([EVERY_KEY, CLEAR_ALL]).collect();
    let half = ((ui.available_width() - 6.0) / 2.0).floor();
    for pair in names.chunks(2) {
        line(ui, 30.0, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for name in pair {
                if Button::new(name).min_width(half).show(ui).clicked() {
                    actions.push(PadAction::Quick((*name).to_owned()));
                }
            }
        });
    }
    muted(ui, "Set now");
    table_header(ui);
    ScrollArea::vertical().min_scrolled_height(200.0).show(ui, |ui| {
        for (key, does) in pad.table.clone() {
            line(ui, 30.0, |ui| {
                let picked = ui.add(eframe::egui::Label::new(key_label(&key)).sense(eframe::egui::Sense::click()));
                muted(ui, &does);
                if picked.clicked() {
                    pad.board.pick_only(std::slice::from_ref(&key));
                    pad.selection_changed();
                }
                ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                    if Button::new("Remove").show(ui).clicked() {
                        actions.push(PadAction::Remove(key.clone()));
                    }
                });
            });
        }
    });
}

fn settings(ui: &mut Ui, pad: &mut Pad, actions: &mut Vec<PadAction>) {
    line(ui, 31.0, |ui| {
        muted(ui, "Toggle");
        combo(ui, &mut pad.toggle, true, None);
    });
    line(ui, 24.0, |ui| {
        muted(ui, "Glows");
        if let Some(color) = swatch(
            ui,
            &pad.toggle_on.clone(),
            "While SteelSeries is held, the toggle key glows this colour when the controller is on",
        ) {
            pad.toggle_on = color;
        }
        muted(ui, "on");
        if let Some(color) = swatch(ui, &pad.toggle_off.clone(), "...and this colour when it's off") {
            pad.toggle_off = color;
        }
        muted(ui, "off");
    });
    line(ui, 34.0, |ui| {
        muted(ui, "Axes move from");
        spin(ui, &mut pad.deadzone, &DEADZONE, None);
        muted(ui, "to");
        spin(ui, &mut pad.full, &FULL, None);
    });
    line(ui, 34.0, |ui| {
        muted(ui, "Curve");
        spin(ui, &mut pad.curve, &CURVE, None);
    });
    let tip = "Normally keys on the controller stop typing while it runs";
    ui.scope(|ui| checkbox(ui, &mut pad.type_too, "Controller keys keep typing too")).response.on_hover_text(tip);
    if right_button(ui, "Use these settings") {
        actions.push(PadAction::UseSettings);
    }
    muted(ui, "Rules, for typing it all at once");
    let width = ui.available_width();
    let hint = eframe::egui::RichText::new("W=ly-\nS=ly+\nLSHIFT=axis:1+\nLCTRL=axis:1-").color(crate::theme::OFF_TEXT);
    let rules = TextEdit::multiline(&mut pad.rules)
        .hint_text(hint)
        .frame(false)
        .background_color(crate::theme::WELL)
        .desired_rows(8)
        .desired_width(width)
        .font(crate::theme::body_font());
    ui.add(rules).on_hover_text(RULES_TIP);
    if right_button(ui, "Use these rules") {
        actions.push(PadAction::ApplyRules);
    }
}

/// A button at the right end of its own row; true when clicked.
fn right_button(ui: &mut Ui, text: &str) -> bool {
    line(ui, 30.0, |ui| {
        ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
            Button::new(text).show(ui).clicked()
        })
        .inner
    })
}

/// The table's header: Key, then what it does.
fn table_header(ui: &mut Ui) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 24.0));
    crate::widgets::paint::fill(ui.painter(), rect, crate::theme::CAP);
    let font = crate::theme::body_font();
    let left = pos2(rect.left() + 8.0, rect.center().y);
    ui.painter().text(left, eframe::egui::Align2::LEFT_CENTER, "Key", font.clone(), crate::theme::TEXT);
    ui.painter().text(rect.center(), eframe::egui::Align2::CENTER_CENTER, "Does", font, crate::theme::TEXT);
}
