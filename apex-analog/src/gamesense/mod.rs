//! GameSense: the documented API games use to send lighting events to SteelSeries keyboards. A game registers its
//! events and binds handlers to them, then posts values; this keeps what it was told and works out every key's
//! colour at any moment. `serve` answers games over HTTP, `discovery` tells them where, and `paint` sends the colours.

pub mod color;
pub mod discovery;
pub mod paint;
pub mod serve;
pub mod zones;

use crate::lights::Rgb;
use color::{Lighting, bitmap_keys, parse};
use serde_json::{Value, json};

/// How long a game stays shown with no events, unless it asks for another time, in seconds.
pub const TIMEOUT: f64 = 15.0;

/// An answer to a request: the HTTP status and a JSON body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

fn ok() -> Reply {
    Reply { status: 200, body: "{}".to_owned() }
}

/// The API's errors, by their documented numbers.
fn error(code: usize) -> Reply {
    const MESSAGES: [&str; 11] = [
        "Game or event string not specified",
        "Game string not specified",
        "Game or event string contains disallowed characters.  Allowed are upper-case A-Z, 0-9, hyphen, and underscore",
        "Game string contains disallowed characters.  Allowed are upper-case A-Z, 0-9, hyphen, and underscore",
        "GameEvent data member is empty",
        "Events for too many games have been registered recently, please try again later",
        "One or more handlers must be specified for binding",
        "That event for that game is reserved",
        "That game is reserved",
        "That event is not registered",
        "That game is not registered",
    ];
    Reply { status: 400, body: json!({ "error": MESSAGES[code] }).to_string() }
}

/// An event a game registered, what its handlers do, and the last value it sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub name: String,
    pub value_optional: bool,
    pub handlers: Vec<Lighting>,
    pub value: Option<f64>,
    pub frame: Value,
    /// When the last value came, in seconds.
    pub since: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub name: String,
    pub display_name: Option<String>,
    pub timeout: f64,
    pub events: Vec<Event>,
    /// When it last sent anything, in seconds.
    pub seen: f64,
}

/// What the games told it, and which one is showing.
#[derive(Debug, Default)]
pub struct GameSense {
    pub games: Vec<Game>,
    pub active: Option<String>,
}

/// GameSense's names: upper-case A-Z, 0-9, hyphen and underscore.
fn valid(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// An object, or a string holding one.
fn object(value: Option<&Value>) -> Option<Value> {
    match value? {
        Value::String(text) => serde_json::from_str::<Value>(text).ok().filter(Value::is_object),
        v @ Value::Object(_) => Some(v.clone()),
        _ => None,
    }
}

fn text<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

impl GameSense {
    /// Answers one request: `path` like `/game_event`, `body` its JSON, at `now` seconds.
    pub fn handle(&mut self, path: &str, body: &str, now: f64) -> Reply {
        let body = serde_json::from_str::<Value>(body).unwrap_or(Value::Null);
        match path {
            "/game_metadata" => self.metadata(&body),
            "/register_game_event" | "/bind_game_event" => self.register(&body, path == "/bind_game_event"),
            "/game_event" => self.event(&body, now),
            "/multiple_game_events" => self.events(&body, now),
            "/game_heartbeat" => self.heartbeat(&body, now),
            "/stop_game" => self.stop(&body),
            "/remove_game_event" => self.remove_event(&body),
            "/remove_game" => self.remove_game(&body),
            "/supports_multiple_game_events" => ok(),
            _ => Reply { status: 404, body: json!({ "error": "No such endpoint" }).to_string() },
        }
    }

    /// The game named in a request body, checked.
    fn game_name(body: &Value) -> Result<String, Reply> {
        match text(body, "game") {
            None => Err(error(1)),
            Some(game) if !valid(game) => Err(error(3)),
            Some(game) => Ok(game.to_owned()),
        }
    }

    /// The game and event named in a request body, checked.
    fn names(body: &Value) -> Result<(String, String), Reply> {
        match (text(body, "game"), text(body, "event")) {
            (Some(game), Some(event)) if valid(game) && valid(event) => Ok((game.to_owned(), event.to_owned())),
            (Some(_), Some(_)) => Err(error(2)),
            _ => Err(error(0)),
        }
    }

    fn game_mut(&mut self, name: &str) -> &mut Game {
        if let Some(i) = self.games.iter().position(|g| g.name == name) {
            return &mut self.games[i];
        }
        let game = Game { name: name.to_owned(), display_name: None, timeout: TIMEOUT, events: Vec::new(), seen: 0.0 };
        self.games.push(game);
        self.games.last_mut().expect("just added")
    }

    fn metadata(&mut self, body: &Value) -> Reply {
        let name = match Self::game_name(body) {
            Ok(name) => name,
            Err(reply) => return reply,
        };
        let game = self.game_mut(&name);
        if let Some(display) = text(body, "game_display_name") {
            game.display_name = Some(display.to_owned());
        }
        if let Some(ms) = body.get("deinitialize_timer_length_ms").and_then(Value::as_f64) {
            game.timeout = ms.clamp(1000.0, 60000.0) / 1000.0;
        }
        ok()
    }

    /// Registers an event, and with `bind` its handlers too: the ones for a per-key keyboard are kept.
    fn register(&mut self, body: &Value, bind: bool) -> Reply {
        let (game, name) = match Self::names(body) {
            Ok(names) => names,
            Err(reply) => return reply,
        };
        let given: Vec<Value> = body.get("handlers").and_then(Value::as_array).cloned().unwrap_or_default();
        if bind && given.is_empty() {
            return error(6);
        }
        let mut handlers = Vec::new();
        for handler in &given {
            match object(Some(handler)).as_ref().map(parse) {
                Some(Ok(Some(lighting))) => handlers.push(lighting),
                Some(Ok(None)) => {}
                Some(Err(why)) => return Reply { status: 400, body: json!({ "error": why }).to_string() },
                None => {
                    return Reply { status: 400, body: json!({ "error": "a handler must be an object" }).to_string() };
                }
            }
        }
        let value_optional = body.get("value_optional").and_then(Value::as_bool).unwrap_or(false);
        let event = Event { name: name.clone(), value_optional, handlers, value: None, frame: Value::Null, since: 0.0 };
        let events = &mut self.game_mut(&game).events;
        match events.iter_mut().find(|e| e.name == name) {
            // registering again keeps the handlers an earlier bind gave it
            Some(old) if !bind => old.value_optional = value_optional,
            Some(old) => *old = event,
            None => events.push(event),
        }
        ok()
    }

    fn event(&mut self, body: &Value, now: f64) -> Reply {
        let game = match Self::names(body) {
            Ok((game, _)) => game,
            Err(reply) => return reply,
        };
        match self.update(&game, body, now) {
            Ok(()) => ok(),
            Err(reply) => reply,
        }
    }

    fn events(&mut self, body: &Value, now: f64) -> Reply {
        let game = match Self::game_name(body) {
            Ok(game) => game,
            Err(reply) => return reply,
        };
        for event in body.get("events").and_then(Value::as_array).into_iter().flatten() {
            let mut one = event.clone();
            one["game"] = Value::from(game.clone());
            if let Err(reply) = Self::names(&one).and_then(|_| self.update(&game, &one, now)) {
                return reply;
            }
        }
        ok()
    }

    /// A new value for an event: it shows the game, and the event's handlers run again unless it's the same value
    /// as before and the event doesn't take values that repeat.
    fn update(&mut self, game: &str, body: &Value, now: f64) -> Result<(), Reply> {
        let data = object(body.get("data")).ok_or_else(|| error(4))?;
        let event_name = text(body, "event").unwrap_or_default().to_owned();
        let value = data.get("value").and_then(|v| v.as_f64().or_else(|| v.as_bool().map(f64::from)));
        let frame = data.get("frame").cloned().unwrap_or(Value::Null);
        let shown = self.game_mut(game);
        shown.seen = now;
        if let Some(event) = shown.events.iter_mut().find(|e| e.name == event_name) {
            let same = value.is_some() && value == event.value && frame == event.frame;
            if event.value_optional || (value.is_some() && !same) {
                event.value = value.or(event.value);
                event.frame = frame;
                event.since = now;
            }
        }
        self.active = Some(game.to_owned());
        Ok(())
    }

    fn heartbeat(&mut self, body: &Value, now: f64) -> Reply {
        match Self::game_name(body) {
            Ok(game) => {
                if let Some(shown) = self.games.iter_mut().find(|g| g.name == game) {
                    shown.seen = now;
                }
                ok()
            }
            Err(reply) => reply,
        }
    }

    fn stop(&mut self, body: &Value) -> Reply {
        match Self::game_name(body) {
            Ok(game) => {
                if self.active.as_deref() == Some(game.as_str()) {
                    self.active = None;
                }
                ok()
            }
            Err(reply) => reply,
        }
    }

    fn remove_event(&mut self, body: &Value) -> Reply {
        let (game, name) = match Self::names(body) {
            Ok(names) => names,
            Err(reply) => return reply,
        };
        let Some(shown) = self.games.iter_mut().find(|g| g.name == game) else { return error(9) };
        let before = shown.events.len();
        shown.events.retain(|e| e.name != name);
        if shown.events.len() == before { error(9) } else { ok() }
    }

    fn remove_game(&mut self, body: &Value) -> Reply {
        let game = match Self::game_name(body) {
            Ok(game) => game,
            Err(reply) => return reply,
        };
        let before = self.games.len();
        self.games.retain(|g| g.name != game);
        if self.active.as_deref() == Some(game.as_str()) {
            self.active = None;
        }
        if self.games.len() == before { error(10) } else { ok() }
    }

    /// Every key's colour at `now` for the game showing, backgrounds first and each event's zone over them, in the
    /// order they were registered. None when no game is showing: it stopped, or sent nothing for its timeout.
    pub fn lighting(&mut self, now: f64) -> Option<Vec<(u8, Rgb)>> {
        let game = self.games.iter().find(|g| Some(&g.name) == self.active.as_ref())?;
        if now - game.seen > game.timeout {
            self.active = None;
            return None;
        }
        let mut keys: Vec<(u8, Rgb)> = Vec::new();
        let mut put = |more: Vec<(u8, Rgb)>| {
            for (hid, rgb) in more {
                match keys.iter_mut().find(|(k, _)| *k == hid) {
                    Some(key) => key.1 = rgb,
                    None => keys.push((hid, rgb)),
                }
            }
        };
        for event in &game.events {
            for handler in &event.handlers {
                if let Lighting::Bitmap { excluded, .. } = handler {
                    let excluded = event.frame.get("excluded-events").map_or_else(|| excluded.clone(), names);
                    let skip = zone_keys_of(game, &excluded);
                    put(event.frame.get("bitmap").and_then(|b| bitmap_keys(b, &skip)).unwrap_or_default());
                }
            }
        }
        for event in &game.events {
            let Some(value) = event.value.or(event.value_optional.then_some(0.0)) else { continue };
            for handler in &event.handlers {
                put(handler.zone_keys(value, &event.frame, now - event.since));
            }
        }
        Some(keys)
    }
}

fn names(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The keys the zone handlers of these events light.
fn zone_keys_of(game: &Game, events: &[String]) -> Vec<u8> {
    let handlers = game.events.iter().filter(|e| events.contains(&e.name)).flat_map(|e| &e.handlers);
    handlers
        .filter_map(|h| match h {
            Lighting::Zone { keys, .. } => Some(keys.clone()),
            Lighting::Bitmap { .. } => None,
        })
        .flatten()
        .collect()
}
