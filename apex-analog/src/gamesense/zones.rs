//! GameSense's named zones for a per-key keyboard, as the HID usages of their keys in the order an effect runs
//! through them: left to right, top to bottom, unless the zone says otherwise.

use crate::keys::LED_HIDS;

/// Single keys, by the names GameSense gives them.
const KEYS: [(&str, u8); 100] = [
    ("a", 0x04),
    ("b", 0x05),
    ("c", 0x06),
    ("d", 0x07),
    ("e", 0x08),
    ("f", 0x09),
    ("g", 0x0A),
    ("h", 0x0B),
    ("i", 0x0C),
    ("j", 0x0D),
    ("k", 0x0E),
    ("l", 0x0F),
    ("m", 0x10),
    ("n", 0x11),
    ("o", 0x12),
    ("p", 0x13),
    ("q", 0x14),
    ("r", 0x15),
    ("s", 0x16),
    ("t", 0x17),
    ("u", 0x18),
    ("v", 0x19),
    ("w", 0x1A),
    ("x", 0x1B),
    ("y", 0x1C),
    ("z", 0x1D),
    ("keyboard-1", 0x1E),
    ("keyboard-2", 0x1F),
    ("keyboard-3", 0x20),
    ("keyboard-4", 0x21),
    ("keyboard-5", 0x22),
    ("keyboard-6", 0x23),
    ("keyboard-7", 0x24),
    ("keyboard-8", 0x25),
    ("keyboard-9", 0x26),
    ("keyboard-0", 0x27),
    ("return", 0x28),
    ("escape", 0x29),
    ("backspace", 0x2A),
    ("tab", 0x2B),
    ("spacebar", 0x2C),
    ("dash", 0x2D),
    ("equal", 0x2E),
    ("l-bracket", 0x2F),
    ("r-bracket", 0x30),
    ("backslash", 0x31),
    ("pound", 0x32),
    ("semicolon", 0x33),
    ("quote", 0x34),
    ("backquote", 0x35),
    ("comma", 0x36),
    ("period", 0x37),
    ("slash", 0x38),
    ("caps", 0x39),
    ("f1", 0x3A),
    ("f2", 0x3B),
    ("f3", 0x3C),
    ("f4", 0x3D),
    ("f5", 0x3E),
    ("f6", 0x3F),
    ("f7", 0x40),
    ("f8", 0x41),
    ("f9", 0x42),
    ("f10", 0x43),
    ("f11", 0x44),
    ("f12", 0x45),
    ("printscreen", 0x46),
    ("scrolllock", 0x47),
    ("pause", 0x48),
    ("insert", 0x49),
    ("home", 0x4A),
    ("pageup", 0x4B),
    ("delete", 0x4C),
    ("end", 0x4D),
    ("pagedown", 0x4E),
    ("rightarrow", 0x4F),
    ("leftarrow", 0x50),
    ("downarrow", 0x51),
    ("uparrow", 0x52),
    ("keypad-num-lock", 0x53),
    ("keypad-divide", 0x54),
    ("keypad-times", 0x55),
    ("keypad-minus", 0x56),
    ("keypad-plus", 0x57),
    ("keypad-enter", 0x58),
    ("keypad-1", 0x59),
    ("keypad-2", 0x5A),
    ("keypad-3", 0x5B),
    ("keypad-4", 0x5C),
    ("keypad-5", 0x5D),
    ("keypad-6", 0x5E),
    ("keypad-7", 0x5F),
    ("keypad-8", 0x60),
    ("keypad-9", 0x61),
    ("keypad-0", 0x62),
    ("keypad-period", 0x63),
    ("l-ctrl", 0xE0),
    ("l-shift", 0xE1),
    ("l-alt", 0xE2),
    ("l-win", 0xE3),
];

/// The modifiers on the right and the SteelSeries key: named in the same list, kept apart only to keep the table
/// above readable. These keyboards have no LED for a menu key (`win-menu`).
const MORE_KEYS: [(&str, u8); 5] =
    [("r-ctrl", 0xE4), ("r-shift", 0xE5), ("r-alt", 0xE6), ("r-win", 0xE7), ("ss-key", 0xF0)];

const FUNCTION: [u8; 12] = [0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45];
const NUMBERS: [u8; 10] = [0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27];
const Q_ROW: [u8; 10] = [0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13];
const A_ROW: [u8; 10] = [0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33];
const Z_ROW: [u8; 10] = [0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38];
const NAV: [u8; 9] = [0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E];
const ARROWS: [u8; 4] = [0x4F, 0x50, 0x51, 0x52];
const KEYPAD: [u8; 17] =
    [0x53, 0x54, 0x55, 0x56, 0x5F, 0x60, 0x61, 0x57, 0x5C, 0x5D, 0x5E, 0x59, 0x5A, 0x5B, 0x58, 0x62, 0x63];
const KEYPAD_NUMS: [u8; 9] = [0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F, 0x60, 0x61];
/// The central area, row by row: the number row, then the three letter rows, then the bottom row.
const MAIN: [u8; 63] = [
    0x35, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x2B, 0x14, 0x1A, 0x08, 0x15,
    0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x31, 0x39, 0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F,
    0x33, 0x34, 0x32, 0x28, 0xE1, 0x64, 0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0xE0, 0xE3,
    0xE2, 0x2C, 0xE6, 0xE7, 0xF0, 0xE4,
];

/// The keys of a named zone, in effect order. `per_key` is true for the `rgb-per-key-zones` device type, which has
/// every zone; the `keyboard` type has only its five groups. None for a zone this keyboard doesn't have.
pub fn zone(name: &str, per_key: bool) -> Option<Vec<u8>> {
    let group: Option<&[u8]> = match name {
        "function-keys" => Some(&FUNCTION),
        "number-keys" => Some(&NUMBERS),
        "main-keyboard" => Some(&MAIN),
        "keypad" => Some(&KEYPAD),
        _ if !per_key => None,
        "q-row" => Some(&Q_ROW),
        "a-row" => Some(&A_ROW),
        "z-row" => Some(&Z_ROW),
        "nav-cluster" => Some(&NAV),
        "arrows" => Some(&ARROWS),
        "keypad-nums" => Some(&KEYPAD_NUMS),
        "all" => Some(&LED_HIDS),
        _ => None,
    };
    if let Some(keys) = group {
        return Some(keys.to_vec());
    }
    per_key.then(|| KEYS.iter().chain(&MORE_KEYS).find(|(n, _)| *n == name).map(|(_, hid)| vec![*hid])).flatten()
}

#[cfg(test)]
mod tests {
    use super::zone;
    use crate::keys::LED_HIDS;

    #[test]
    fn every_key_a_zone_names_has_an_led() {
        let names = super::KEYS.iter().chain(&super::MORE_KEYS).map(|(n, _)| *n);
        let groups = ["function-keys", "number-keys", "main-keyboard", "keypad", "q-row", "a-row", "z-row"];
        let groups = groups.into_iter().chain(["nav-cluster", "arrows", "keypad-nums", "all"]);
        for name in names.chain(groups) {
            for hid in zone(name, true).unwrap() {
                assert!(LED_HIDS.contains(&hid), "{name}: {hid:#04x}");
            }
        }
    }

    #[test]
    fn rows_run_left_to_right_from_the_key_they_are_named_for() {
        assert_eq!(zone("q-row", true).unwrap()[..2], [0x14, 0x1A]);
        assert_eq!(zone("arrows", true).unwrap(), [0x4F, 0x50, 0x51, 0x52]);
        assert_eq!(zone("keypad-nums", true).unwrap().len(), 9);
    }

    #[test]
    fn the_keyboard_type_has_only_its_groups() {
        assert!(zone("function-keys", false).is_some());
        assert_eq!(zone("w", false), None);
        assert_eq!(zone("macro-keys", true), None, "no macro keys on these keyboards");
    }
}
