use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, vec2};
use std::sync::{Arc, Mutex};
use steelmc_app::runner::Runner;
use steelmc_app::tray::{BatteryTray, TraySwitch};

#[derive(Default)]
struct State {
    on: bool,
    turned: Vec<bool>,
    fail: Option<String>,
    absent: Option<String>,
}

struct FakeTray(Arc<Mutex<State>>);

impl BatteryTray for FakeTray {
    fn is_on(&mut self) -> Result<bool, String> {
        let state = self.0.lock().unwrap();
        state.absent.clone().map_or(Ok(state.on), Err)
    }

    fn turn(&mut self, on: bool) -> Result<(), String> {
        let mut state = self.0.lock().unwrap();
        state.turned.push(on);
        if let Some(why) = state.fail.clone() {
            return Err(why);
        }
        state.on = on;
        Ok(())
    }
}

fn switch(state: State) -> (TraySwitch, Arc<Mutex<State>>) {
    let state = Arc::new(Mutex::new(state));
    let mut switch = TraySwitch::new(Runner::inline(Box::new(FakeTray(state.clone()))));
    switch.look();
    switch.pump();
    (switch, state)
}

const BAR: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(700.0, 38.0) };

fn click(switch: &mut TraySwitch, pos: Pos2) {
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    let button =
        |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for event in [Event::PointerMoved(pos), button(true), button(false)] {
        let input = egui::RawInput { screen_rect: Some(BAR), events: vec![event], ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| switch.show(ui, BAR));
        });
        switch.pump();
    }
}

#[test]
fn clicking_it_turns_the_tray_on_and_off() {
    let (mut switch, state) = switch(State::default());
    assert!(switch.known && !switch.on);
    let label = BAR.right_center() - vec2(30.0, 0.0);
    click(&mut switch, label);
    assert!(switch.on && state.lock().unwrap().on);
    click(&mut switch, label);
    assert!(!switch.on);
    assert_eq!(state.lock().unwrap().turned, [true, false]);
}

#[test]
fn a_tray_that_does_not_start_leaves_it_off_and_says_why() {
    let (mut switch, state) = switch(State { fail: Some("No space left on device".to_owned()), ..State::default() });
    switch.turn(true);
    switch.pump();
    assert_eq!((switch.on, switch.problem.as_str()), (false, "No space left on device"));
    state.lock().unwrap().fail = None;
    switch.turn(true);
    switch.pump();
    assert_eq!((switch.on, switch.problem.as_str()), (true, ""));
}

#[test]
fn it_cannot_be_clicked_without_the_program() {
    let (mut switch, state) =
        switch(State { absent: Some("steelmc-tray couldn't start".to_owned()), ..State::default() });
    assert!(!switch.known);
    click(&mut switch, BAR.right_center() - vec2(30.0, 0.0));
    assert_eq!(state.lock().unwrap().turned.len(), 0);
}
