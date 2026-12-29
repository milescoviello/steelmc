use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::runner::Runner;
use steelmc_app::sound::{Heard, Preset, Side, SoundDevice, SoundPage};
use steelmc_audio::cli::{self, Change};
use steelmc_audio::control::{Endpoint, Running};
use steelmc_audio::eq::OUTPUT_PRESETS;
use steelmc_audio::settings::Settings;

struct State {
    heard: Heard,
    calls: Vec<String>,
    fail: Option<String>,
}

struct FakeSound(Arc<Mutex<State>>);

impl FakeSound {
    fn doing(&self, call: String, then: impl FnOnce(&mut Heard)) -> Result<(), String> {
        let mut state = self.0.lock().unwrap();
        if let Some(e) = &state.fail {
            return Err(e.clone());
        }
        state.calls.push(call);
        then(&mut state.heard);
        Ok(())
    }
}

impl SoundDevice for FakeSound {
    fn hear(&mut self) -> Result<Heard, String> {
        Ok(self.0.lock().unwrap().heard.clone())
    }

    fn turn(&mut self, on: bool) -> Result<(), String> {
        self.doing(format!("turn {on}"), |heard| {
            heard.settings.on = on;
            heard.running = on.then(|| playing(&json!({"mix": "balance"})));
        })
    }

    fn change(&mut self, change: Change) -> Result<(), String> {
        self.doing(format!("{change:?}"), |heard| heard.settings = cli::change(&heard.settings, change).0)
    }

    fn start_at_login(&mut self, on: bool) -> Result<(), String> {
        self.doing(format!("login {on}"), |heard| heard.at_login = on)
    }
}

fn playing(more: &Value) -> Running {
    let mut state = json!({"running": true, "output": "Arctis Nova 7", "note": ""});
    state.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    Running { pid: 7, state: Some(state) }
}

fn endpoint(name: &str, description: &str) -> Endpoint {
    Endpoint { name: name.to_owned(), description: description.to_owned() }
}

fn page(settings: Settings, running: Option<Running>) -> (SoundPage, Arc<Mutex<State>>) {
    let heard = Heard {
        settings,
        running,
        outputs: vec![endpoint("nova", "Arctis Nova 7"), endpoint("speakers", "Speakers")],
        mics: vec![endpoint("nova_mic", "Arctis Nova 7 mic")],
        at_login: false,
    };
    let state = Arc::new(Mutex::new(State { heard, calls: Vec::new(), fail: None }));
    let mut page = SoundPage::new(Runner::inline(Box::new(FakeSound(state.clone()))));
    page.refresh();
    page.pump();
    (page, state)
}

fn on() -> Settings {
    Settings { on: true, ..Settings::default() }
}

fn calls(page: &mut SoundPage, state: &Arc<Mutex<State>>) -> Vec<String> {
    page.pump();
    std::mem::take(&mut state.lock().unwrap().calls)
}

#[test]
fn it_says_where_it_plays_and_leaves_the_balance_to_a_dial() {
    let (page, _) = page(on(), Some(playing(&json!({"mix": "dial", "game": 100, "chat": 40}))));
    assert_eq!((page.title.as_str(), page.on, page.balance_enabled), ("Playing to Arctis Nova 7", true, false));
    assert_eq!(page.mix_text, "Set by the headset's dial: Game 100%, Chat 40%");
    assert_eq!(page.balance, -60, "the slider sits where the dial is");

    let (page, _) = self::page(on(), Some(playing(&json!({"mix": "the headset"}))));
    assert_eq!(
        (page.mix_text.as_str(), page.balance_enabled),
        ("This headset mixes them itself: turn its dial.", false)
    );

    let (page, _) = self::page(Settings { balance: 40, ..on() }, Some(playing(&json!({"mix": "balance"}))));
    assert_eq!((page.mix_text.as_str(), page.balance_enabled, page.balance), ("Game 60%, Chat 100%", true, 40));
}

#[test]
fn it_says_what_it_is_waiting_for() {
    let waiting = |state: Value| page(on(), Some(Running { pid: 7, state: Some(state) })).0;
    let no_headset = waiting(json!({"running": false, "note": "No SteelSeries headset output is there now."}));
    assert_eq!(no_headset.title, "Waiting for the headset");
    assert_eq!(no_headset.detail, "Plug it in, or pick another output.");
    let nothing = waiting(json!({"running": false, "output": "Arctis Nova 7", "note": "There's nothing to do."}));
    assert_eq!((nothing.title.as_str(), nothing.detail.as_str()), ("Waiting", "There's nothing to do."));
    let (off, _) = page(Settings::default(), None);
    assert_eq!((off.title.as_str(), off.on), ("Off", false));
}

#[test]
fn each_control_makes_its_own_change() {
    let (mut page, state) = page(on(), Some(playing(&json!({"mix": "balance"}))));
    page.output.pick(&Some("speakers".to_owned()));
    page.output_picked();
    page.mic.pick(&Some("nova_mic".to_owned()));
    page.mic_picked();
    page.mix = false;
    page.mix_picked();
    page.at_login = true;
    page.at_login_picked();
    page.turn(false);
    assert_eq!(
        calls(&mut page, &state),
        ["Output(Some(\"speakers\"))", "Mic(Some(\"nova_mic\"))", "Mix(false)", "login true", "turn false"]
    );
    assert_eq!((page.title.as_str(), page.mix, page.at_login, page.turning), ("Off", false, true, false));
    assert_eq!(page.output.text(), "Speakers");
}

#[test]
fn an_equalizer_is_a_preset_or_your_own_gains() {
    let (mut page, state) = page(on(), Some(playing(&json!({}))));
    let names = |page: &SoundPage| page.output_eq.preset.texts();
    assert_eq!(names(&page), ["Off", "Flat", "Bass", "Treble", "Voices"]);
    page.output_eq.preset.pick(&Preset::Named("bass"));
    page.preset_picked(Side::Output);
    page.pump();
    assert_eq!(state.lock().unwrap().heard.settings.eq, Some(OUTPUT_PRESETS[1].1));
    assert_eq!(page.output_eq.gains, [60, 50, 40, 20, 0, 0, 0, 0, 0, 0]);

    page.output_eq.gains[9] = -35;
    page.gains_picked(Side::Output);
    page.pump();
    assert_eq!(page.output_eq.preset.text(), "Your own");
    assert_eq!(state.lock().unwrap().heard.settings.eq.map(|b| b[9]), Some(-3.5));
    assert_eq!(state.lock().unwrap().heard.settings.mic_eq, None);

    page.output_eq.preset.pick(&Preset::Off);
    page.preset_picked(Side::Output);
    page.pump();
    assert_eq!((state.lock().unwrap().heard.settings.eq, page.output_eq.gains), (None, [0; 10]));
    assert_eq!(names(&page), ["Off", "Flat", "Bass", "Treble", "Voices"]);
}

#[test]
fn an_output_that_went_away_is_still_shown() {
    let (page, _) = page(Settings { output: Some("dock".to_owned()), ..on() }, None);
    assert_eq!(page.output.text(), "dock (not there now)");
}

#[test]
fn a_failure_is_said_and_the_page_goes_back_to_what_is_true() {
    let (mut page, state) = page(Settings::default(), None);
    state.lock().unwrap().fail = Some("pipewire isn't installed".to_owned());
    page.turn(true);
    page.pump();
    assert_eq!((page.status.text.as_str(), page.status.kind.as_str()), ("pipewire isn't installed", "bad"));
    assert_eq!((page.on, page.turning), (false, false));
}

#[test]
fn a_refresh_leaves_a_slider_that_is_held_alone() {
    let (mut page, _) = page(on(), Some(playing(&json!({"mix": "balance"}))));
    page.held = true;
    page.balance = -70;
    page.output_eq.gains[0] = 90;
    page.refresh();
    page.pump();
    assert_eq!((page.balance, page.output_eq.gains[0], page.mix_text.as_str()), (-70, 90, "Game 100%, Chat 30%"));
}

const SCREEN: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1285.0, 900.0));

fn draw(page: &mut SoundPage, ctx: &egui::Context, events: Vec<Event>) -> Vec<(String, Rect)> {
    let input = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
    let drawn = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| page.show(ui));
    });
    let texts = drawn.shapes.into_iter().filter_map(|s| match s.shape {
        egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.galley.rect.translate(t.pos.to_vec2()))),
        _ => None,
    });
    texts.collect()
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

#[test]
fn the_button_and_a_dragged_band_work_with_a_real_pointer() {
    let (mut page, state) = page(Settings::default(), None);
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    let find = |texts: &[(String, Rect)], wanted: &str| {
        texts.iter().find(|(text, _)| text == wanted).unwrap_or_else(|| panic!("no {wanted} in {texts:?}")).1.center()
    };
    let turn_on = find(&draw(&mut page, &ctx, vec![]), "Turn on");
    for event in [Event::PointerMoved(turn_on), pointer(turn_on, true), pointer(turn_on, false)] {
        draw(&mut page, &ctx, vec![event]);
    }
    assert_eq!(calls(&mut page, &state), ["turn true"]);

    let texts = draw(&mut page, &ctx, vec![]);
    find(&texts, "Turn off");
    let lowest_band = find(&texts, "31");
    let (from, to) = (lowest_band - vec2(0.0, 60.0), lowest_band - vec2(0.0, 1000.0));
    for event in [Event::PointerMoved(from), pointer(from, true), Event::PointerMoved(to)] {
        draw(&mut page, &ctx, vec![event]);
        assert_eq!(calls(&mut page, &state), Vec::<String>::new());
    }
    assert_eq!(page.output_eq.gains[0], 120);
    draw(&mut page, &ctx, vec![pointer(to, false)]);
    assert_eq!(calls(&mut page, &state), ["Eq(Some([12.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]))"]);
}
