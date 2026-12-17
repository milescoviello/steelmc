//! GameSense, against the examples and rules in its public API documentation.

use apex_analog::gamesense::{GameSense, Reply, TIMEOUT};
use serde_json::{Value, json};

fn post(gs: &mut GameSense, path: &str, body: &Value, now: f64) -> Reply {
    gs.handle(path, &body.to_string(), now)
}

fn error_of(reply: &Reply) -> (u16, String) {
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    (reply.status, body["error"].as_str().unwrap_or_default().to_owned())
}

fn rgb(r: u8, g: u8, b: u8) -> Value {
    json!({"red": r, "green": g, "blue": b})
}

/// A game with one event bound to `handler`, then sent `value` at time 0.
fn with(handler: &Value, value: &Value) -> GameSense {
    let mut gs = GameSense::default();
    let bind = json!({"game": "ADVENTURE", "event": "HEALTH", "handlers": [handler]});
    assert_eq!(post(&mut gs, "/bind_game_event", &bind, 0.0).status, 200);
    post(&mut gs, "/game_event", &json!({"game": "ADVENTURE", "event": "HEALTH", "data": {"value": value}}), 0.0);
    gs
}

/// The colour lit on these keys (by HID usage) at `now`, in order.
fn colours(gs: &mut GameSense, keys: &[u8], now: f64) -> Vec<[u8; 3]> {
    let lit = gs.lighting(now).expect("a game is showing");
    keys.iter().map(|k| lit.iter().find(|(hid, _)| hid == k).map_or([9, 9, 9], |(_, c)| *c)).collect()
}

const F_KEYS: [u8; 12] = [0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45];

#[test]
fn requests_that_name_nothing_get_the_documented_errors() {
    let mut gs = GameSense::default();
    let cases = [
        ("/register_game_event", json!({"game": "G"}), "Game or event string not specified"),
        ("/game_metadata", json!({}), "Game string not specified"),
        (
            "/game_event",
            json!({"game": "g", "event": "E", "data": {}}),
            "Game or event string contains disallowed characters.  Allowed are upper-case A-Z, 0-9, hyphen, and underscore",
        ),
        (
            "/game_heartbeat",
            json!({"game": "my game"}),
            "Game string contains disallowed characters.  Allowed are upper-case A-Z, 0-9, hyphen, and underscore",
        ),
        ("/game_event", json!({"game": "G", "event": "E"}), "GameEvent data member is empty"),
        (
            "/bind_game_event",
            json!({"game": "G", "event": "E", "handlers": []}),
            "One or more handlers must be specified for binding",
        ),
        ("/remove_game_event", json!({"game": "G", "event": "E"}), "That event is not registered"),
        ("/remove_game", json!({"game": "G"}), "That game is not registered"),
    ];
    for (path, body, message) in cases {
        assert_eq!(error_of(&post(&mut gs, path, &body, 0.0)), (400, message.to_owned()), "{path} {body}");
    }
    assert_eq!(post(&mut gs, "/nope", &json!({}), 0.0).status, 404);
    assert_eq!(post(&mut gs, "/supports_multiple_game_events", &json!({}), 0.0).status, 200);
}

#[test]
fn the_health_example_fills_the_function_keys_as_a_bar() {
    let gradient = json!({"gradient": {"zero": rgb(255, 0, 0), "hundred": rgb(0, 255, 0)}});
    let handler = json!({"device-type": "keyboard", "zone": "function-keys", "color": gradient, "mode": "percent"});
    let mut gs = with(&handler, &json!(55));
    // 55% of 12 keys is 6.6: six full, the seventh at 0.6, the rest dark; the colour 55% of the way to green
    let full = [115, 140, 0];
    let mut want = vec![full; 6];
    want.push([69, 84, 0]);
    want.extend([[0, 0, 0]; 5]);
    assert_eq!(colours(&mut gs, &F_KEYS, 0.0), want);
}

#[test]
fn a_static_colour_is_dark_at_zero() {
    let handler =
        json!({"device-type": "rgb-per-key-zones", "zone": "escape", "color": rgb(255, 0, 255), "mode": "color"});
    let mut gs = with(&handler, &json!(1));
    assert_eq!(colours(&mut gs, &[0x29], 0.0), [[255, 0, 255]]);
    let mut gs = with(&handler, &json!(0));
    assert_eq!(colours(&mut gs, &[0x29], 0.0), [[0, 0, 0]]);
}

#[test]
fn ranges_pick_the_colour_for_the_value_and_nothing_outside_them() {
    let gradient = json!({"gradient": {"zero": rgb(255, 0, 0), "hundred": rgb(0, 255, 0)}});
    let ranges = json!([{"low": 0, "high": 10, "color": rgb(255, 0, 0)}, {"low": 11, "high": 100, "color": gradient}]);
    let handler = json!({"device-type": "rgb-per-key-zones", "zone": "q", "color": ranges, "mode": "color"});
    assert_eq!(colours(&mut with(&handler, &json!(0)), &[0x14], 0.0), [[255, 0, 0]], "a range's own static colour");
    assert_eq!(colours(&mut with(&handler, &json!(100)), &[0x14], 0.0), [[0, 255, 0]]);
    assert_eq!(colours(&mut with(&handler, &json!(150)), &[0x14], 0.0), [[0, 0, 0]]);
}

#[test]
fn count_lights_that_many_keys_of_a_custom_zone_in_its_order() {
    let handler = json!({"device-type": "rgb-per-key-zones", "custom-zone-keys": [26, 4, 22, 7], "mode": "count", "color": rgb(255, 255, 255)});
    let mut gs = with(&handler, &json!(2));
    assert_eq!(colours(&mut gs, &[26, 4, 22, 7], 0.0), [[255, 255, 255], [255, 255, 255], [0, 0, 0], [0, 0, 0]]);
}

#[test]
fn the_escape_example_flashes_five_times_then_stays_on() {
    let rate = json!({"frequency": 2, "repeat_limit": 5});
    let handler = json!({"device-type": "rgb-per-key-zones", "zone": "escape", "mode": "color", "color": rgb(255, 0, 0), "rate": rate});
    let mut gs = with(&handler, &json!(1));
    let at = |gs: &mut GameSense, t: f64| colours(gs, &[0x29], t)[0];
    assert_eq!(at(&mut gs, 0.1), [255, 0, 0]);
    assert_eq!(at(&mut gs, 0.3), [0, 0, 0]);
    assert_eq!(at(&mut gs, 2.3), [0, 0, 0], "the fifth flash is still going");
    assert_eq!(at(&mut gs, 2.6), [255, 0, 0]);
    assert_eq!(at(&mut gs, 2.8), [255, 0, 0], "on for good after five");
}

#[test]
fn context_colour_comes_with_the_event() {
    let mut gs = GameSense::default();
    let handler = json!({"device-type": "rgb-per-key-zones", "zone": "w", "mode": "context-color", "context-frame-key": "zone-one-color"});
    let bind = json!({"game": "G", "event": "E", "value_optional": true, "handlers": [handler]});
    post(&mut gs, "/bind_game_event", &bind, 0.0);
    let data = json!({"frame": {"zone-one-color": rgb(0, 255, 0)}});
    post(&mut gs, "/game_event", &json!({"game": "G", "event": "E", "data": data}), 0.0);
    assert_eq!(colours(&mut gs, &[0x1A], 0.0), [[0, 255, 0]]);
}

#[test]
fn a_repeated_value_does_not_start_a_flash_again_unless_values_may_repeat() {
    let rate = json!({"frequency": 1, "repeat_limit": 1});
    let handler = json!({"device-type": "rgb-per-key-zones", "zone": "escape", "mode": "color", "color": rgb(255, 0, 0), "rate": rate});
    let mut gs = with(&handler, &json!(1));
    post(&mut gs, "/game_event", &json!({"game": "ADVENTURE", "event": "HEALTH", "data": {"value": 1}}), 5.0);
    assert_eq!(gs.games[0].events[0].since, 0.0);
    assert_eq!(colours(&mut gs, &[0x29], 5.7)[0], [255, 0, 0], "its one flash ended long ago");
}

#[test]
fn a_game_stops_showing_after_its_timeout_a_stop_or_its_own_timer() {
    let handler = json!({"device-type": "keyboard", "zone": "function-keys", "mode": "color", "color": rgb(1, 2, 3)});
    let mut gs = with(&handler, &json!(1));
    assert!(gs.lighting(TIMEOUT - 1.0).is_some());
    post(&mut gs, "/game_heartbeat", &json!({"game": "ADVENTURE"}), TIMEOUT - 1.0);
    assert!(gs.lighting(TIMEOUT + 5.0).is_some(), "the heartbeat kept it");
    assert!(gs.lighting(2.0 * TIMEOUT).is_none());

    let mut gs = with(&handler, &json!(1));
    post(&mut gs, "/stop_game", &json!({"game": "ADVENTURE"}), 1.0);
    assert!(gs.lighting(1.0).is_none());

    let mut gs = with(&handler, &json!(1));
    post(&mut gs, "/game_metadata", &json!({"game": "ADVENTURE", "deinitialize_timer_length_ms": 2000}), 0.0);
    assert!(gs.lighting(1.5).is_some());
    assert!(gs.lighting(2.5).is_none());
}

#[test]
fn several_events_come_in_one_request() {
    let mut gs = GameSense::default();
    for (event, key) in [("A", "w"), ("B", "s")] {
        let handler = json!({"device-type": "rgb-per-key-zones", "zone": key, "mode": "color", "color": rgb(9, 9, 9)});
        post(&mut gs, "/bind_game_event", &json!({"game": "G", "event": event, "handlers": [handler]}), 0.0);
    }
    let events = json!([{"event": "A", "data": {"value": 1}}, {"event": "B", "data": {"value": 0}}]);
    assert_eq!(post(&mut gs, "/multiple_game_events", &json!({"game": "G", "events": events}), 0.0).status, 200);
    assert_eq!(colours(&mut gs, &[0x1A, 0x16], 0.0), [[9, 9, 9], [0, 0, 0]]);
}

#[test]
fn handlers_for_other_devices_are_passed_over_and_strings_are_read_as_json() {
    let mut gs = GameSense::default();
    let mouse = json!({"device-type": "mouse", "zone": "wheel", "mode": "color", "color": rgb(1, 1, 1)});
    let keyboard =
        json!({"device-type": "rgb-per-key-zones", "zone": "a", "mode": "color", "color": rgb(7, 7, 7)}).to_string();
    let bind = json!({"game": "G", "event": "E", "handlers": [mouse, keyboard]});
    assert_eq!(post(&mut gs, "/bind_game_event", &bind, 0.0).status, 200);
    assert_eq!(gs.games[0].events[0].handlers.len(), 1);
    post(&mut gs, "/game_event", &json!({"game": "G", "event": "E", "data": "{\"value\": 5}"}), 0.0);
    assert_eq!(colours(&mut gs, &[0x04], 0.0), [[7, 7, 7]]);
}

/// A 22 by 6 grid with each cell's colour naming its place: red the column, green the row.
fn grid() -> Value {
    Value::Array((0..132).map(|i| json!([i % 22, i / 22, 0])).collect())
}

#[test]
fn a_bitmap_colours_each_key_from_the_cell_under_it() {
    let mut gs = GameSense::default();
    let bind = json!({"game": "G", "event": "BG", "value_optional": true, "handlers": [{"device-type": "rgb-per-key-zones", "mode": "bitmap"}]});
    post(&mut gs, "/bind_game_event", &bind, 0.0);
    post(&mut gs, "/game_event", &json!({"game": "G", "event": "BG", "data": {"frame": {"bitmap": grid()}}}), 0.0);
    // Esc in the top left cell, Q on the third row, the numpad's Num Lock on the second row near the right
    assert_eq!(colours(&mut gs, &[0x29, 0x14, 0x53], 0.0), [[0, 0, 0], [2, 2, 0], [19, 1, 0]]);
}

#[test]
fn a_partial_bitmap_leaves_the_keys_of_the_events_it_excludes() {
    let mut gs = GameSense::default();
    let bg = json!({"device-type": "rgb-per-key-zones", "mode": "partial-bitmap", "excluded-events": ["HEALTH"]});
    post(
        &mut gs,
        "/bind_game_event",
        &json!({"game": "G", "event": "BG", "value_optional": true, "handlers": [bg]}),
        0.0,
    );
    let health =
        json!({"device-type": "rgb-per-key-zones", "zone": "function-keys", "mode": "color", "color": rgb(0, 0, 200)});
    post(&mut gs, "/bind_game_event", &json!({"game": "G", "event": "HEALTH", "handlers": [health]}), 0.0);
    post(&mut gs, "/game_event", &json!({"game": "G", "event": "BG", "data": {"frame": {"bitmap": grid()}}}), 0.0);
    // before HEALTH has a value, its keys are left alone: the bitmap doesn't paint them
    let lit = gs.lighting(0.0).unwrap();
    assert!(lit.iter().all(|(hid, _)| !F_KEYS.contains(hid)));
    post(&mut gs, "/game_event", &json!({"game": "G", "event": "HEALTH", "data": {"value": 50}}), 0.0);
    assert_eq!(colours(&mut gs, &[0x3A, 0x29], 0.0), [[0, 0, 200], [0, 0, 0]]);
}
