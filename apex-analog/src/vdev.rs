//! Virtual devices for games and the desktop: an Xbox 360 layout controller, a mouse, pedals, plain axes, and a
//! keyboard.

use crate::Error;
use crate::codes::{keycode, keycodes};
use crate::inputs::Inputs;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use steelmc_hid::uinput::{Capabilities, EV_ABS, EV_KEY, EV_REL, EV_SYN};

/// One virtual input device; it goes away when dropped.
pub trait VirtualDevice: Send {
    fn emit(&mut self, kind: u16, code: u16, value: i32);
    fn sync(&mut self) {
        self.emit(EV_SYN, 0, 0);
    }
    /// Its /dev/input/eventN.
    fn path(&self) -> Option<String>;
}

const BUS_USB: u16 = 3;
const BUS_VIRTUAL: u16 = 6;

struct Real(steelmc_hid::uinput::Uinput);

impl VirtualDevice for Real {
    fn emit(&mut self, kind: u16, code: u16, value: i32) {
        let _ = self.0.emit(kind, code, value);
    }
    fn path(&self) -> Option<String> {
        self.0.path()
    }
}

/// uinput itself.
pub fn uinput_device(
    name: &str,
    ids: (u16, u16, u16, u16),
    caps: &Capabilities,
) -> Result<Box<dyn VirtualDevice>, Error> {
    steelmc_hid::uinput::Uinput::create(name, ids, caps).map(|d| Box::new(Real(d)) as Box<dyn VirtualDevice>).map_err(
        |e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => Error::AccessDenied(
                "No permission for /dev/uinput. Run ./install.sh from the apex-analog folder once.".to_owned(),
            ),
            std::io::ErrorKind::NotFound => {
                Error::AccessDenied("/dev/uinput is missing. Load the module: sudo modprobe uinput".to_owned())
            }
            _ => Error::Apex(format!("Can't make a virtual device: {e}")),
        },
    )
}

fn path_of(device: &dyn VirtualDevice) -> String {
    device.path().unwrap_or_else(|| "None".to_owned())
}

/// A virtual controller with the Xbox 360 layout, which games and Proton already understand. Sticks run -1 to 1,
/// triggers 0 to 1, the rest are on or off.
pub struct Gamepad {
    device: Box<dyn VirtualDevice>,
    pub path: String,
    values: Vec<(String, f64)>,
    sent: Vec<((u16, u16), i32)>,
}

pub const STICKS: [(&str, u16); 4] = [("lx", 0x00), ("ly", 0x01), ("rx", 0x03), ("ry", 0x04)];
pub const TRIGGERS: [(&str, u16); 2] = [("lt", 0x02), ("rt", 0x05)];
pub const BUTTONS: [(&str, u16); 11] = [
    ("a", 0x130),
    ("b", 0x131),
    ("x", 0x133),
    ("y", 0x134),
    ("lb", 0x136),
    ("rb", 0x137),
    ("back", 0x13A),
    ("start", 0x13B),
    ("guide", 0x13C),
    ("ls", 0x13D),
    ("rs", 0x13E),
];
pub const DPAD: [(&str, (u16, i32)); 4] =
    [("dpad_left", (0x10, -1)), ("dpad_right", (0x10, 1)), ("dpad_up", (0x11, -1)), ("dpad_down", (0x11, 1))];
const STICK_MAX: f64 = 32767.0;
const TRIGGER_MAX: f64 = 1023.0;

fn find<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// A value one of the devices takes: a level, or on and off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Level(f64),
    On(bool),
}

impl Value {
    fn level(self) -> f64 {
        match self {
            Value::Level(v) => v,
            Value::On(b) => f64::from(u8::from(b)),
        }
    }
}

impl Gamepad {
    pub fn new(maker: &mut dyn Inputs, name: &str) -> Result<Gamepad, Error> {
        let mut abses: Vec<(u16, i32, i32)> = STICKS.iter().map(|(_, c)| (*c, -32768, 32767)).collect();
        abses.extend(TRIGGERS.iter().map(|(_, c)| (*c, 0, 1023)));
        abses.extend([(0x10, -1, 1), (0x11, -1, 1)]);
        let caps = Capabilities { keys: BUTTONS.iter().map(|(_, c)| *c).collect(), rels: Vec::new(), abses };
        let device = maker.device(name, (BUS_USB, 0x045E, 0x028E, 0x0110), &caps)?;
        Ok(Gamepad { path: path_of(device.as_ref()), device, values: Vec::new(), sent: Vec::new() })
    }

    fn send(&mut self, kind: u16, code: u16, value: i32) -> bool {
        let last = self.sent.iter().find(|(k, _)| *k == (kind, code)).map_or(0, |(_, v)| *v);
        if last == value {
            return false;
        }
        match self.sent.iter_mut().find(|(k, _)| *k == (kind, code)) {
            Some(entry) => entry.1 = value,
            None => self.sent.push(((kind, code), value)),
        }
        self.device.emit(kind, code, value);
        true
    }

    /// Sets controls by name, in order, then syncs once if anything changed.
    pub fn set(&mut self, values: &[(String, Value)]) -> Result<(), Error> {
        let mut changed = false;
        for (name, value) in values {
            match self.values.iter_mut().find(|(n, _)| n == name) {
                Some(entry) => entry.1 = value.level(),
                None => self.values.push((name.clone(), value.level())),
            }
            if let Some(code) = find(&STICKS, name) {
                changed |= self.send(EV_ABS, code, (value.level().clamp(-1.0, 1.0) * STICK_MAX) as i32);
            } else if let Some(code) = find(&TRIGGERS, name) {
                changed |= self.send(EV_ABS, code, (value.level().clamp(0.0, 1.0) * TRIGGER_MAX) as i32);
            } else if let Some(code) = find(&BUTTONS, name) {
                changed |= self.send(EV_KEY, code, i32::from(value.level() != 0.0));
            } else if let Some((axis, _)) = find(&DPAD, name) {
                let hat: i32 = DPAD
                    .iter()
                    .filter(|(_, (a, _))| *a == axis)
                    .map(|(n, (_, sign))| {
                        sign * i32::from(self.values.iter().find(|(v, _)| v == n).is_some_and(|(_, v)| *v != 0.0))
                    })
                    .sum();
                changed |= self.send(EV_ABS, axis, hat);
            } else {
                return Err(Error::Invalid(format!("no control called {}", steelmc_common::py_repr(name))));
            }
        }
        if changed {
            self.device.sync();
        }
        Ok(())
    }

    fn center(&mut self) {
        let mut all: Vec<(String, Value)> =
            STICKS.iter().chain(&TRIGGERS).map(|(n, _)| ((*n).to_owned(), Value::Level(0.0))).collect();
        all.extend(BUTTONS.iter().map(|(n, _)| ((*n).to_owned(), Value::On(false))));
        all.extend(DPAD.iter().map(|(n, _)| ((*n).to_owned(), Value::On(false))));
        let _ = self.set(&all);
    }
}

impl Drop for Gamepad {
    fn drop(&mut self) {
        self.center();
    }
}

pub const MOUSE_BUTTONS: [(&str, u16); 3] = [("left", 0x110), ("right", 0x111), ("middle", 0x112)];
const MOUSE_AXES: [(&str, u16); 4] = [("x", 0x00), ("y", 0x01), ("hwheel", 0x06), ("wheel", 0x08)];

/// A virtual mouse.
pub struct Mouse {
    device: Box<dyn VirtualDevice>,
    pub path: String,
}

impl Mouse {
    pub fn new(maker: &mut dyn Inputs) -> Result<Mouse, Error> {
        let caps = Capabilities {
            keys: MOUSE_BUTTONS.iter().map(|(_, c)| *c).collect(),
            rels: MOUSE_AXES.iter().map(|(_, c)| *c).collect(),
            abses: Vec::new(),
        };
        let device = maker.device("Apex Analog Mouse", (BUS_VIRTUAL, 0x1209, 0x0001, 1), &caps)?;
        Ok(Mouse { path: path_of(device.as_ref()), device })
    }

    /// Moves along the axes given, in order, then syncs if any moved.
    pub fn rel(&mut self, amounts: &[(String, i64)]) {
        let mut moved = false;
        for (axis, amount) in amounts {
            if *amount != 0 {
                if let Some(code) = find(&MOUSE_AXES, axis) {
                    self.device.emit(EV_REL, code, *amount as i32);
                    moved = true;
                }
            }
        }
        if moved {
            self.device.sync();
        }
    }

    pub fn button(&mut self, name: &str, down: bool) {
        if let Some(code) = find(&MOUSE_BUTTONS, name) {
            self.device.emit(EV_KEY, code, i32::from(down));
            self.device.sync();
        }
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        for (_, code) in MOUSE_BUTTONS {
            self.device.emit(EV_KEY, code, 0);
        }
        self.device.sync();
    }
}

pub const PEDALS: [(&str, u16); 6] =
    [("clutch", 0x00), ("handbrake", 0x01), ("pedal3", 0x02), ("pedal4", 0x03), ("pedal5", 0x04), ("pedal6", 0x05)];
const PEDAL_MAX: f64 = 4095.0;

/// Extra analog levers on a device of their own, so they reach a game with no default bindings to collide with.
pub struct Pedals {
    device: Box<dyn VirtualDevice>,
    pub path: String,
    sent: Vec<(String, i32)>,
}

impl Pedals {
    pub fn new(maker: &mut dyn Inputs) -> Result<Pedals, Error> {
        let caps = Capabilities {
            keys: vec![0x120],
            rels: Vec::new(),
            abses: PEDALS.iter().map(|(_, c)| (*c, 0, 4095)).collect(),
        };
        let device = maker.device("Apex Analog Pedals", (BUS_USB, 0x1209, 0x0003, 1), &caps)?;
        Ok(Pedals { path: path_of(device.as_ref()), device, sent: Vec::new() })
    }

    pub fn set(&mut self, values: &[(String, f64)]) {
        let mut changed = false;
        for (name, value) in values {
            let number = (value.clamp(0.0, 1.0) * PEDAL_MAX) as i32;
            if self.sent.iter().find(|(n, _)| n == name).map_or(0, |(_, v)| *v) != number {
                match self.sent.iter_mut().find(|(n, _)| n == name) {
                    Some(entry) => entry.1 = number,
                    None => self.sent.push((name.clone(), number)),
                }
                if let Some(code) = find(&PEDALS, name) {
                    self.device.emit(EV_ABS, code, number);
                }
                changed = true;
            }
        }
        if changed {
            self.device.sync();
        }
    }
}

impl Drop for Pedals {
    fn drop(&mut self) {
        let rest: Vec<(String, f64)> = PEDALS.iter().map(|(n, _)| ((*n).to_owned(), 0.0)).collect();
        self.set(&rest);
    }
}

/// X Y Z RX RY RZ throttle rudder: eight to a device, since games that read DirectInput take eight per device.
const AXIS_CODES: [u16; 8] = [0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07];
pub const AXIS_LIMIT: u32 = 64;
const AXIS_MAX: f64 = 4095.0;

/// As many plain analog axes as wanted, so any key can be its own axis: axis:1 to axis:64.
pub struct Axes {
    devices: Vec<(u32, Box<dyn VirtualDevice>)>,
    pub paths: Vec<String>,
    sent: Vec<(u32, i32)>,
    /// Where each axis rests: the middle for one two keys share, otherwise the bottom.
    pub rest: Vec<(u32, f64)>,
}

impl Axes {
    pub fn new(maker: &mut dyn Inputs, numbers: &BTreeSet<u32>, centred: &BTreeSet<u32>) -> Result<Axes, Error> {
        let banks: BTreeSet<u32> = numbers.iter().map(|n| (n - 1) / 8).collect();
        let mut devices = Vec::new();
        for bank in banks {
            let caps = Capabilities {
                keys: vec![0x120],
                rels: Vec::new(),
                abses: AXIS_CODES.iter().map(|c| (*c, 0, 4095)).collect(),
            };
            let product = 0x0010 + bank as u16;
            devices.push((
                bank,
                maker.device(&format!("Apex Analog Axes {}", bank + 1), (BUS_USB, 0x1209, product, 1), &caps)?,
            ));
        }
        let paths = devices.iter().map(|(_, d)| path_of(d.as_ref())).collect();
        let rest: Vec<(u32, f64)> =
            numbers.iter().map(|&n| (n, if centred.contains(&n) { 0.5 } else { 0.0 })).collect();
        let mut axes = Axes { devices, paths, sent: Vec::new(), rest: rest.clone() };
        axes.set(&rest);
        Ok(axes)
    }

    pub fn set(&mut self, values: &[(u32, f64)]) {
        let mut changed: Vec<u32> = Vec::new();
        for &(number, value) in values {
            let level = (value.clamp(0.0, 1.0) * AXIS_MAX) as i32;
            if self.sent.iter().find(|(n, _)| *n == number).map(|(_, v)| *v) != Some(level) {
                match self.sent.iter_mut().find(|(n, _)| *n == number) {
                    Some(entry) => entry.1 = level,
                    None => self.sent.push((number, level)),
                }
                let (bank, index) = ((number - 1) / 8, (number - 1) % 8);
                if let Some((_, device)) = self.devices.iter_mut().find(|(b, _)| *b == bank) {
                    device.emit(EV_ABS, AXIS_CODES[index as usize], level);
                }
                if !changed.contains(&bank) {
                    changed.push(bank);
                }
            }
        }
        changed.sort_unstable();
        for bank in changed {
            if let Some((_, device)) = self.devices.iter_mut().find(|(b, _)| *b == bank) {
                device.sync();
            }
        }
    }
}

impl Drop for Axes {
    fn drop(&mut self) {
        let rest = self.rest.clone();
        self.set(&rest);
    }
}

/// A virtual keyboard, shared with whatever passes the real keyboard's other keys through.
pub struct VirtualKeys {
    device: Box<dyn VirtualDevice>,
    pub path: String,
    pub down: BTreeSet<u16>,
}

pub type SharedKeys = Arc<Mutex<VirtualKeys>>;

impl VirtualKeys {
    /// A keyboard that can send these codes, or every key with a name when there are none.
    pub fn new(maker: &mut dyn Inputs, codes: Option<&BTreeSet<u16>>) -> Result<VirtualKeys, Error> {
        let all = || keycodes().map(|(_, c)| c).collect::<BTreeSet<u16>>();
        let keys: Vec<u16> = codes.filter(|c| !c.is_empty()).map_or_else(all, Clone::clone).into_iter().collect();
        let caps = Capabilities { keys, rels: Vec::new(), abses: Vec::new() };
        Ok(VirtualKeys::on(maker.device("Apex Analog Keys", (BUS_VIRTUAL, 0x1209, 0x0002, 1), &caps)?))
    }

    /// The keyboard on a device already made.
    pub fn on(device: Box<dyn VirtualDevice>) -> VirtualKeys {
        VirtualKeys { path: path_of(device.as_ref()), device, down: BTreeSet::new() }
    }

    /// Value 1 down, 0 up, 2 auto-repeat.
    pub fn send(&mut self, code: u16, value: i32) {
        if value == 0 {
            self.down.remove(&code);
        } else {
            self.down.insert(code);
        }
        self.device.emit(EV_KEY, code, value);
        self.device.sync();
    }

    pub fn tap(&mut self, name: &str) -> Result<(), Error> {
        let code = keycode(name)?;
        self.send(code, 1);
        self.send(code, 0);
        Ok(())
    }
}

impl Drop for VirtualKeys {
    fn drop(&mut self) {
        for code in self.down.clone() {
            self.send(code, 0);
        }
    }
}
