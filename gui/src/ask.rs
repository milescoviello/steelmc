//! Yes-or-no questions whose button says what will happen, and the timers that let a slider drag become one change.

use crate::theme::title_font;
use crate::widgets::button::Button;
use crate::widgets::panel::label;
use eframe::egui::{Context, Id, Modal, RichText};
use std::time::{Duration, Instant};

/// A question waiting for an answer, and what to do on yes.
pub struct Question<T> {
    pub title: &'static str,
    pub text: String,
    pub yes: &'static str,
    pub then: T,
}

/// How a page gets its answers: from the person (a dialog), or always the same one (tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    Ask,
    Always(bool),
}

impl Confirm {
    /// Ask, or answer straight away: what to do now, if anything.
    pub fn ask<T>(self, waiting: &mut Option<Question<T>>, question: Question<T>) -> Option<T> {
        match self {
            Confirm::Ask => {
                *waiting = Some(question);
                None
            }
            Confirm::Always(yes) => yes.then_some(question.then),
        }
    }
}

/// The dialog for a waiting question; what to do once it's answered yes.
pub fn dialog<T>(ctx: &Context, waiting: &mut Option<Question<T>>) -> Option<T> {
    let question = waiting.as_ref()?;
    let (mut yes, mut no) = (false, false);
    Modal::new(Id::new("question")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(RichText::new(question.title).font(title_font()));
        label(ui, &question.text);
        ui.horizontal(|ui| {
            yes = Button::new(question.yes).primary().show(ui).clicked();
            no = Button::new("Cancel").show(ui).clicked();
        });
    });
    no |= ctx.input(|i| i.key_pressed(eframe::egui::Key::Escape));
    if yes || no {
        let question = waiting.take()?;
        return yes.then_some(question.then);
    }
    None
}

/// Fires once, a while after the last start: a slider drag or a run of edits becomes one change.
#[derive(Clone, Copy, Debug)]
pub struct Timer {
    after: Duration,
    due: Option<Instant>,
}

impl Timer {
    pub fn new(ms: u64) -> Timer {
        Timer { after: Duration::from_millis(ms), due: None }
    }

    pub fn start(&mut self) {
        self.due = Some(Instant::now() + self.after);
    }

    pub fn active(&self) -> bool {
        self.due.is_some()
    }

    /// Whether it fires now: it's due, or `now` is None, meaning don't wait (tests).
    pub fn fire(&mut self, now: Option<Instant>) -> bool {
        let fire = self.due.is_some_and(|due| now.is_none_or(|now| now >= due));
        if fire {
            self.due = None;
        }
        fire
    }

    pub fn due(&self) -> Option<Instant> {
        self.due
    }
}
