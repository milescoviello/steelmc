//! GameSense on the keyboard's screen, against the examples in its public documentation.

use apex_analog::Error;
use apex_analog::gamesense::GameSense;
use apex_analog::gamesense::paint::{Display, HOLD, ScreenPainter};
use apex_analog::gamesense::screen::Shown;
use serde_json::{Value, json};

/// A game whose event E has this screen handler, sent `data` at time 0.
fn showing(datas: &Value, data: &Value, value_optional: bool) -> GameSense {
    let mut gs = GameSense::default();
    let handler = json!({"device-type": "screened", "mode": "screen", "zone": "one", "datas": datas});
    let bind = json!({"game": "G", "event": "E", "value_optional": value_optional, "handlers": [handler]});
    assert_eq!(gs.handle("/bind_game_event", &bind.to_string(), 0.0).status, 200);
    gs.handle("/game_event", &json!({"game": "G", "event": "E", "data": data}).to_string(), 0.0);
    gs
}

fn lines(texts: &[&str]) -> Shown {
    Shown::Lines(texts.iter().map(|t| (*t).to_owned()).collect())
}

#[test]
fn text_has_its_prefix_and_suffix_around_the_value() {
    let mut gs =
        showing(&json!([{"has-text": true, "prefix": "Got ", "suffix": " kills"}]), &json!({"value": 15}), false);
    assert_eq!(gs.screen(0.0), Some(lines(&["Got 15 kills"])));
}

#[test]
fn a_progress_bar_under_a_header() {
    let datas = json!([{"lines": [{"arg": "", "prefix": "Progress"}, {"has-progress-bar": true}]}]);
    let mut gs = showing(&datas, &json!({"value": 50}), false);
    assert_eq!(
        gs.screen(0.0),
        Some(lines(&["Progress", "\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2591}\u{2591}\u{2591}\u{2591}\u{2591}"]))
    );
}

#[test]
fn custom_text_comes_with_the_event() {
    let datas = json!([{"has-text": true, "context-frame-key": "custom-text"}]);
    let mut gs = showing(&datas, &json!({"frame": {"custom-text": "Round 2"}}), true);
    assert_eq!(gs.screen(0.0), Some(lines(&["Round 2"])));
    gs.handle(
        "/game_event",
        &json!({"game": "G", "event": "E", "data": {"frame": {"custom-text": "Round 3"}}}).to_string(),
        1.0,
    );
    assert_eq!(gs.screen(1.0), Some(lines(&["Round 3"])));
}

#[test]
fn a_timed_frame_gives_way_to_the_next_and_the_last_stays() {
    let datas = json!([
        {"has-text": true, "suffix": "Headshot!", "length-millis": 250, "arg": "", "icon-id": 7},
        {"has-text": true, "suffix": " kills", "icon-id": 6}
    ]);
    let mut gs = showing(&datas, &json!({"value": 15}), false);
    assert_eq!(gs.screen(0.1), Some(lines(&["Headshot!"])));
    assert_eq!(gs.screen(0.3), Some(lines(&["15 kills"])));
    assert_eq!(gs.screen(10.0), Some(lines(&["15 kills"])));
}

#[test]
fn frames_repeat_when_asked_and_otherwise_the_screen_goes_back() {
    let datas = json!([
        {"has-text": true, "suffix": " frame 1", "length-millis": 200},
        {"has-text": true, "suffix": " frame 2", "length-millis": 200, "repeats": true}
    ]);
    let mut gs = showing(&datas, &json!({"value": 15}), false);
    assert_eq!(gs.screen(0.1), Some(lines(&["15 frame 1"])));
    assert_eq!(gs.screen(0.3), Some(lines(&["15 frame 2"])));
    assert_eq!(gs.screen(0.5), Some(lines(&["15 frame 1"])));
    let once = json!([{"has-text": true, "suffix": " kills", "length-millis": 250}]);
    let mut gs = showing(&once, &json!({"value": 15}), false);
    assert_eq!(gs.screen(0.1), Some(lines(&["15 kills"])));
    assert_eq!(gs.screen(0.3), None, "back to the screen's own views");
}

#[test]
fn ranges_choose_the_frames_for_the_value() {
    let datas = json!([
        {"low": 0, "high": 15, "datas": [{"has-text": true, "prefix": "low "}]},
        {"low": 16, "high": 100, "datas": [{"has-text": true, "prefix": "high "}]}
    ]);
    assert_eq!(showing(&datas, &json!({"value": 3}), false).screen(0.0), Some(lines(&["low 3"])));
    assert_eq!(showing(&datas, &json!({"value": 40}), false).screen(0.0), Some(lines(&["high 40"])));
}

#[test]
fn a_picture_lands_in_the_panels_own_layout() {
    let mut image = vec![0u8; 640];
    image[0] = 0b1000_0000; // the top left pixel
    image[16] = 0b0100_0000; // the second pixel of the second row
    let datas = json!([{"has-text": false, "image-data": image}]);
    let mut gs = showing(&datas, &json!({"value": 1}), false);
    let Some(Shown::Picture(panel)) = gs.screen(0.0) else { panic!("a picture") };
    // the panel packs 8 rows a byte, a page of 128 columns at a time
    assert_eq!((panel[0], panel[1], panel.iter().filter(|b| **b != 0).count()), (0b01, 0b10, 2));
    let mut sent = vec![0u8; 640];
    sent[639] = 1; // the bottom right pixel
    let mut gs = showing(&datas, &json!({"value": 1, "frame": {"image-data-128x40": sent}}), false);
    let Some(Shown::Picture(panel)) = gs.screen(0.0) else { panic!("a picture") };
    assert_eq!((panel[4 * 128 + 127], panel.iter().filter(|b| **b != 0).count()), (0b1000_0000, 1));
}

#[test]
fn other_screen_sizes_are_passed_over_and_the_latest_event_shows() {
    let mut gs = GameSense::default();
    let small = json!({"device-type": "screened-128x36", "mode": "screen", "datas": [{"has-text": true}]});
    gs.handle("/bind_game_event", &json!({"game": "G", "event": "A", "handlers": [small]}).to_string(), 0.0);
    assert_eq!(gs.games[0].events[0].screens.len(), 0);
    for (event, prefix) in [("B", "b "), ("C", "c ")] {
        let handler = json!({"device-type": "screened-128x40", "mode": "screen", "datas": [{"has-text": true, "prefix": prefix}]});
        gs.handle("/bind_game_event", &json!({"game": "G", "event": event, "handlers": [handler]}).to_string(), 0.0);
    }
    gs.handle("/game_event", &json!({"game": "G", "event": "C", "data": {"value": 2}}).to_string(), 1.0);
    gs.handle("/game_event", &json!({"game": "G", "event": "B", "data": {"value": 1}}).to_string(), 2.0);
    assert_eq!(gs.screen(2.0), Some(lines(&["b 1"])));
}

#[derive(Default)]
struct Screen {
    calls: Vec<String>,
}

impl Display for Screen {
    fn show(&mut self, shown: &Shown, seconds: f64) -> Result<(), Error> {
        self.calls.push(format!("show {shown:?} for {seconds}"));
        Ok(())
    }

    fn clear(&mut self) -> Result<(), Error> {
        self.calls.push("clear".to_owned());
        Ok(())
    }
}

#[test]
fn the_screen_is_sent_on_change_renewed_while_it_stays_and_cleared_once() {
    let (mut painter, mut screen) = (ScreenPainter::default(), Screen::default());
    let a = || Some(lines(&["a"]));
    painter.update(a(), 0.0, &mut screen).unwrap();
    painter.update(a(), 0.5, &mut screen).unwrap();
    painter.update(a(), 1.0, &mut screen).unwrap();
    painter.update(Some(lines(&["b"])), 1.2, &mut screen).unwrap();
    painter.update(None, 1.3, &mut screen).unwrap();
    painter.update(None, 1.4, &mut screen).unwrap();
    let show = |t: &str| format!("show Lines([\"{t}\"]) for {HOLD}");
    assert_eq!(screen.calls, [show("a"), show("a"), show("b"), "clear".to_owned()]);
}
