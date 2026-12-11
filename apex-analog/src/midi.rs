//! The keyboard as a MIDI instrument: press speed sets velocity, hold depth sets per-key pressure, SPACE sustains,
//! LSHIFT is the mod wheel, TAB and CAPS bend pitch up and down.

use crate::Error;
use crate::curve::{AT_REST_MM, TRAVEL_MM};
use crate::effects::SharedInputs;
use crate::holder::{Depths, Holder, KeyHolder, in_channel_order};
use crate::keys::key_name;
use std::io::Write;
use std::time::Duration;
use steelmc_common::py_repr;

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const NOTE_ON: u8 = 6;
const NOTE_OFF: u8 = 7;
const KEY_PRESSURE: u8 = 8;
const CONTROLLER: u8 = 10;
const CHANNEL_PRESSURE: u8 = 12;
const PITCH_BEND: u8 = 13;

pub fn note_name(note: u8) -> String {
    format!("{}{}", NOTE_NAMES[usize::from(note % 12)], i32::from(note / 12) - 1)
}

/// Key name -> MIDI note. Z is C3 in the piano layout; each octave moves everything 12 notes.
pub fn midi_layout(name: &str, octave: i64) -> Result<Vec<(&'static str, u8)>, Error> {
    let base = 48 + 12 * octave;
    let rows: Vec<(&str, i64)> = match name {
        // the shape of a piano: the row above each white-key row holds the black keys
        "piano" => vec![("ZSXDCVGBHNJM,L.;/", base), ("Q2W3ER5T6Y7UI9O0P[=]", base + 12)],
        // every key one note up from its left neighbour, every row a fourth above the one below, like a guitar
        "grid" => vec![
            ("ZXCVBNM,./", base - 12),
            ("ASDFGHJKL;'", base - 7),
            ("QWERTYUIOP[]\\", base - 2),
            ("1234567890-=", base + 3),
        ],
        _ => return Err(Error::Invalid(format!("unknown layout {}. Layouts: piano grid", py_repr(name)))),
    };
    let mut out: Vec<(&'static str, u8)> = Vec::new();
    for (keys, start) in rows {
        for (i, key) in keys.chars().enumerate() {
            let number = start + i as i64;
            if (0..=127).contains(&number) {
                let (name, note) = (key_name(&key.to_string())?, number as u8);
                match out.iter_mut().find(|(k, _)| *k == name) {
                    Some(entry) => entry.1 = note,
                    None => out.push((name, note)),
                }
            }
        }
    }
    Ok(out)
}

/// Press speed in mm/s -> MIDI velocity 1-127, on a log scale, because that's how loudness feels.
pub fn midi_velocity(speed: f64, soft: f64, hard: f64) -> u8 {
    if speed <= soft {
        return 1;
    }
    (1.0 + (126.0 * (speed / soft).ln() / (hard / soft).ln()).trunc()).min(127.0) as u8
}

/// Where notes and controllers go: a virtual MIDI port, or a stand-in in tests. Channels count from 0.
pub trait MidiOut {
    /// Its client:port, for connecting synths to.
    fn address(&self) -> String;
    fn note_on(&mut self, channel: u8, note: u8, velocity: u8);
    fn note_off(&mut self, channel: u8, note: u8, velocity: u8);
    fn key_pressure(&mut self, channel: u8, note: u8, pressure: u8);
    fn controller(&mut self, channel: u8, number: u32, value: i32);
    fn channel_pressure(&mut self, channel: u8, pressure: i32);
    fn pitch_bend(&mut self, channel: u8, value: i32);
    fn close(&mut self);
}

fn note_data(channel: u8, note: u8, velocity: u8) -> [u8; 12] {
    [channel, note, velocity, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

fn control_data(channel: u8, number: u32, value: i32) -> [u8; 12] {
    let mut data = [0; 12];
    data[0] = channel;
    data[4..8].copy_from_slice(&number.to_le_bytes());
    data[8..].copy_from_slice(&value.to_le_bytes());
    data
}

/// A virtual MIDI port any ALSA, JACK or PipeWire app can connect to.
pub struct AlsaMidi {
    sequencer: Option<steelmc_hid::alsa::Sequencer>,
    address: String,
}

impl AlsaMidi {
    pub fn open(name: &str) -> Result<AlsaMidi, Error> {
        let opened = steelmc_hid::alsa::Sequencer::open(name).map_err(|e| match e {
            steelmc_hid::alsa::MidiError::NoLibrary => {
                Error::Apex("MIDI needs libasound (alsa-lib), which wasn't found.".to_owned())
            }
            steelmc_hid::alsa::MidiError::NoSequencer => Error::AccessDenied(
                "Could not open the ALSA sequencer (/dev/snd/seq). Is your user in the audio group?".to_owned(),
            ),
        })?;
        Ok(AlsaMidi { address: format!("{}:{}", opened.client, opened.port()), sequencer: Some(opened) })
    }

    fn send(&mut self, kind: u8, data: [u8; 12]) {
        if let Some(sequencer) = self.sequencer.as_mut() {
            let _ = sequencer.send(kind, &data);
        }
    }
}

impl MidiOut for AlsaMidi {
    fn address(&self) -> String {
        self.address.clone()
    }
    fn note_on(&mut self, channel: u8, note: u8, velocity: u8) {
        self.send(NOTE_ON, note_data(channel, note, velocity));
    }
    fn note_off(&mut self, channel: u8, note: u8, velocity: u8) {
        self.send(NOTE_OFF, note_data(channel, note, velocity));
    }
    fn key_pressure(&mut self, channel: u8, note: u8, pressure: u8) {
        self.send(KEY_PRESSURE, note_data(channel, note, pressure));
    }
    fn controller(&mut self, channel: u8, number: u32, value: i32) {
        self.send(CONTROLLER, control_data(channel, number, value));
    }
    fn channel_pressure(&mut self, channel: u8, pressure: i32) {
        self.send(CHANNEL_PRESSURE, control_data(channel, 0, pressure));
    }
    fn pitch_bend(&mut self, channel: u8, value: i32) {
        self.send(PITCH_BEND, control_data(channel, 0, value));
    }
    fn close(&mut self) {
        self.sequencer = None;
    }
}

/// A key that plays a note: whether it sounds, when it left rest, and the pressure last sent.
#[derive(Clone, Copy, Default)]
struct NoteKey {
    on: bool,
    started: Option<f64>,
    pressure: i32,
}

/// The options `midi` takes.
pub struct MidiOptions<'a> {
    pub layout: &'a str,
    pub octave: i64,
    pub channel: i64,
    pub note_at: f64,
    pub aftertouch: &'a str,
    pub soft: f64,
    pub hard: f64,
    pub ccs: Vec<(String, i64)>,
    pub grab: bool,
    pub pause_key: Option<&'a str>,
}

pub struct MidiInstrument {
    holder: KeyHolder,
    notes: Vec<(&'static str, u8)>,
    channel: u8,
    note_at: f64,
    aftertouch: String,
    soft: f64,
    hard: f64,
    ccs: Vec<(&'static str, i64)>,
    pub midi: Box<dyn MidiOut>,
    state: Vec<NoteKey>,
    /// How many keys hold each sounding note down.
    pub sounding: Vec<(u8, u32)>,
    cc_values: Vec<(&'static str, i32)>,
    pressure: i32,
    pub bend: i32,
    now: f64,
}

const BEND_DOWN: &str = "CAPS";
const BEND_UP: &str = "TAB";

impl MidiInstrument {
    pub fn new(o: &MidiOptions, inputs: &SharedInputs, sleep: fn(Duration)) -> Result<MidiInstrument, Error> {
        let mut holder = KeyHolder::new(o.grab, o.pause_key, inputs.clone(), sleep)?;
        if !["poly", "channel", "off"].contains(&o.aftertouch) {
            return Err(Error::Invalid("--aftertouch should be poly, channel or off".to_owned()));
        }
        if !(1..=16).contains(&o.channel) {
            return Err(Error::Invalid("--channel should be 1 to 16".to_owned()));
        }
        let notes = midi_layout(o.layout, o.octave)?;
        let mut ccs: Vec<(&'static str, i64)> = vec![("SPACE", 64), ("LSHIFT", 1)];
        for (key, number) in &o.ccs {
            let name = key_name(key)?;
            match ccs.iter_mut().find(|(k, _)| *k == name) {
                Some(entry) => entry.1 = *number,
                None => ccs.push((name, *number)),
            }
        }
        let notes: Vec<(&'static str, u8)> =
            notes.into_iter().filter(|(k, _)| !ccs.iter().any(|(c, _)| c == k)).collect();
        holder.keys = in_channel_order(
            notes.iter().map(|(k, _)| *k).chain(ccs.iter().map(|(k, _)| *k)).chain([BEND_DOWN, BEND_UP]),
        );
        let midi = inputs.borrow_mut().midi("Apex Analog")?;
        Ok(MidiInstrument {
            holder,
            state: vec![NoteKey::default(); notes.len()],
            notes,
            channel: u8::try_from(o.channel - 1).unwrap_or(0),
            note_at: o.note_at,
            aftertouch: o.aftertouch.to_owned(),
            soft: o.soft,
            hard: o.hard,
            ccs,
            midi,
            sounding: Vec::new(),
            cc_values: Vec::new(),
            pressure: 0,
            bend: 0,
            now: 0.0,
        })
    }

    fn press(&mut self, note: u8, velocity: u8) {
        let count = if let Some(entry) = self.sounding.iter_mut().find(|(n, _)| *n == note) {
            entry.1 += 1;
            entry.1
        } else {
            self.sounding.push((note, 1));
            1
        };
        if count == 1 {
            self.midi.note_on(self.channel, note, velocity); // two keys can share a note; it starts once
        }
    }

    fn lift(&mut self, note: u8) {
        if let Some(i) = self.sounding.iter().position(|(n, _)| *n == note) {
            self.sounding[i].1 -= 1;
            if self.sounding[i].1 == 0 {
                self.sounding.remove(i);
                self.midi.note_off(self.channel, note, 64);
            }
        }
    }

    pub fn cc_value(&self, key: &str) -> i32 {
        self.cc_values.iter().find(|(k, _)| *k == key).map_or(0, |(_, v)| *v)
    }

    fn play(&mut self, depths: &Depths, dt: f64) {
        self.now += dt;
        let released: &Depths = &[];
        let depths = if self.holder.paused() { released } else { depths };
        let depth = |key: &str| depths.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, mm)| *mm);
        let mut strongest = 0;
        for i in 0..self.notes.len() {
            let (key, note) = self.notes[i];
            let (mm, mut state) = (depth(key), self.state[i]);
            if !state.on {
                if mm < AT_REST_MM {
                    state.started = None;
                } else if state.started.is_none() {
                    state.started = Some(self.now - dt); // it left rest some time since the last reading
                }
                if mm >= self.note_at {
                    let speed = (self.note_at - AT_REST_MM) / (self.now - state.started.unwrap_or(self.now)).max(0.001);
                    (state.on, state.pressure) = (true, 0);
                    self.press(note, midi_velocity(speed, self.soft, self.hard));
                }
            } else if mm <= self.note_at - 0.4 {
                (state.on, state.started) = (false, None);
                self.lift(note);
            } else {
                let pressure = (127.0 * ((mm - self.note_at) / (TRAVEL_MM - self.note_at)).clamp(0.0, 1.0)) as i32;
                strongest = strongest.max(pressure);
                let changed = (pressure - state.pressure).abs() >= 2
                    || ((pressure == 0 || pressure == 127) && pressure != state.pressure);
                if self.aftertouch == "poly" && changed {
                    state.pressure = pressure;
                    self.midi.key_pressure(self.channel, note, pressure as u8);
                }
            }
            self.state[i] = state;
        }
        if self.aftertouch == "channel" && strongest != self.pressure {
            self.pressure = strongest;
            self.midi.channel_pressure(self.channel, strongest);
        }
        for i in 0..self.ccs.len() {
            let (key, number) = self.ccs[i];
            let value = (127.0 * depth(key) / TRAVEL_MM) as i32;
            let last = self.cc_value(key);
            if (value - last).abs() >= 2 || ((value == 0 || value == 127) && value != last) {
                match self.cc_values.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = value,
                    None => self.cc_values.push((key, value)),
                }
                self.midi.controller(self.channel, number as u32, value);
            }
        }
        let bend = (8191.0 * (depth(BEND_UP) - depth(BEND_DOWN)) / TRAVEL_MM) as i32;
        if (bend - self.bend).abs() >= 64 || (bend == 0 && self.bend != 0) {
            self.bend = bend;
            self.midi.pitch_bend(self.channel, bend);
        }
    }
}

impl Holder for MidiInstrument {
    fn keys(&self) -> &[&'static str] {
        &self.holder.keys
    }

    fn attach(&mut self, err: &mut dyn Write) -> Result<(), Error> {
        let held = self.holder.keys.clone();
        self.holder.attach(&held, err)
    }

    fn update(&mut self, depths: &Depths, dt: f64, _err: &mut dyn Write) -> Result<(), Error> {
        self.play(depths, dt);
        Ok(())
    }

    fn release(&mut self, _err: &mut dyn Write) -> Result<(), Error> {
        self.play(&[], 0.0);
        self.midi.controller(self.channel, 123, 0); // all notes off, in case a synth missed one
        self.holder.stop_holding();
        Ok(())
    }

    fn close(&mut self, err: &mut dyn Write) -> Result<(), Error> {
        self.release(err)?;
        self.midi.close();
        self.holder.close_keys();
        Ok(())
    }

    fn lines(&self, rate: f64) -> Vec<String> {
        let mut notes: Vec<u8> = self.sounding.iter().map(|(n, _)| *n).collect();
        notes.sort_unstable();
        let playing = if notes.is_empty() {
            "-".to_owned()
        } else {
            notes.iter().map(|&n| note_name(n)).collect::<Vec<_>>().join(" ")
        };
        let mut lines = vec![
            format!("apex-analog midi  {rate:.0} updates/s  ALSA port {} \"Apex Analog\"", self.midi.address()),
            String::new(),
            format!("Playing: {playing}"),
            format!(
                "Sustain {:3}   Mod wheel {:3}   Pitch bend {:+5}",
                self.cc_value("SPACE"),
                self.cc_value("LSHIFT"),
                self.bend
            ),
            String::new(),
            "Z row and Q row are piano keys. SPACE sustains, LSHIFT is the mod wheel, TAB and CAPS bend pitch."
                .to_owned(),
        ];
        lines.extend(self.holder.lines());
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::{midi_layout, midi_velocity, note_name};

    #[test]
    fn notes() {
        assert_eq!(note_name(48), "C3");
        assert_eq!(note_name(61), "C#4");
        let piano = midi_layout("piano", 0).unwrap();
        assert_eq!(piano[0], ("Z", 48));
        assert!(piano.contains(&("Q", 60)));
        assert!(midi_layout("harp", 0).is_err());
        assert_eq!(midi_layout("piano", 7).unwrap().len(), 0);
        assert_eq!(midi_velocity(4.0, 8.0, 160.0), 1);
        assert_eq!(midi_velocity(160.0, 8.0, 160.0), 127);
        assert_eq!(midi_velocity(40.0, 8.0, 160.0), 68);
    }
}
