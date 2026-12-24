use super::DevicesPage;
use super::guided::{Guided, Stage};
use crate::widgets::button::Button;
use crate::widgets::panel::{cell, heading, label, line, muted, note};
use eframe::egui::Ui;
use steelmc_devices::check::{self, Look};

#[derive(Clone, Copy)]
enum Pressed {
    Try,
    Skip,
    Stop,
    Answer(Option<bool>),
    Measure,
    Report,
    End,
}

impl DevicesPage {
    pub(super) fn check_panel(&mut self, ui: &mut Ui, title: &str) {
        let Some(guided) = self.guided.as_ref() else { return };
        heading(ui, &format!("Checking the {title}"));
        note(ui, &intro(guided));
        let pressed = match guided.stage {
            Stage::Offer(index) => offer(ui, guided, index),
            Stage::Sending => {
                muted(ui, "Waiting for the device.");
                None
            }
            Stage::Asking(index) => asking(ui, guided, index),
            Stage::Measuring(_) => {
                label(ui, &format!("Measuring: {}.", check::KEEP_MOVING));
                None
            }
            Stage::Done => done(ui, guided),
        };
        match pressed {
            Some(Pressed::Try) => self.try_setting(),
            Some(Pressed::Skip) => self.skip_setting(),
            Some(Pressed::Stop) => self.stop_check(),
            Some(Pressed::Answer(seen)) => self.answer(seen),
            Some(Pressed::Measure) => self.measure(),
            Some(Pressed::Report) => self.report_check(),
            Some(Pressed::End) => self.end_check(),
            None => {}
        }
    }
}

fn intro(guided: &Guided) -> String {
    let mut text = String::new();
    if guided.experimental {
        text.push_str("Changing its settings is experimental: nobody has tried them on a real one here yet. ");
    }
    text.push_str("One setting at a time: it's set, you say whether it took, and it's put back. ");
    text.push_str("Nothing is saved to the device.");
    if guided.saves {
        text.push_str(" Anything left changed comes back when it loses power.");
    }
    text
}

fn buttons(ui: &mut Ui, row: &[(&str, bool, Pressed)]) -> Option<Pressed> {
    let mut pressed = None;
    line(ui, 32.0, |ui| {
        for (i, (text, primary, _)) in row.iter().enumerate() {
            let button = Button::new(text);
            let button = if *primary { button.primary() } else { button };
            if button.show(ui).clicked() {
                pressed = Some(i);
            }
        }
    });
    pressed.map(|i| row[i].2)
}

fn offer(ui: &mut Ui, guided: &Guided, index: usize) -> Option<Pressed> {
    let trial = guided.trial(index)?;
    label(ui, &format!("{}/{} {}", index + 1, guided.plan.len(), check::describe(trial, guided.saves)));
    buttons(ui, &[("Try it", true, Pressed::Try), ("Skip", false, Pressed::Skip), ("Stop", false, Pressed::Stop)])
}

fn asking(ui: &mut Ui, guided: &Guided, index: usize) -> Option<Pressed> {
    match &guided.trial(index)?.look {
        Look::Ask(question) => {
            label(ui, question);
            let row = [
                ("Yes", true, Pressed::Answer(Some(true))),
                ("No", false, Pressed::Answer(Some(false))),
                ("Can't tell", false, Pressed::Answer(None)),
            ];
            buttons(ui, &row)
        }
        Look::PollingRate(hertz) => {
            label(ui, &format!("It's set to {hertz} Hz. Press Measure, and {}.", check::KEEP_MOVING));
            buttons(ui, &[("Measure", true, Pressed::Measure), ("Can't measure", false, Pressed::Answer(None))])
        }
        Look::NothingToSee => None,
    }
}

fn done(ui: &mut Ui, guided: &Guided) -> Option<Pressed> {
    let rows = check::result_rows(&guided.plan, &guided.outcomes);
    let width = ui.available_width();
    let columns = [0.24, 0.16, 0.36, 0.24].map(|share| share * width);
    line(ui, 22.0, |ui| {
        for (text, column) in ["Setting", "Tried", "Took?", "Put back"].iter().zip(columns) {
            cell(ui, column, |ui| label(ui, text));
        }
    });
    for row in rows {
        line(ui, 22.0, |ui| {
            for (text, column) in row.iter().zip(columns) {
                cell(ui, column, |ui| muted(ui, text));
            }
        });
    }
    buttons(ui, &[("Report how it went", true, Pressed::Report), ("Back to the settings", false, Pressed::End)])
}
