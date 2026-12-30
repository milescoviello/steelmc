//! Asked of the X server, which works on Wayland too: the desktop hands its layout to `XWayland`. Only an X window is
//! told which of several layouts is in use, so it's always the first.

use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xkb::{ConnectionExt, ID, KeySymMap, MapPart, VMod};
use xkeysym::Keysym;

const X_CODE_FOR_LINUX_0: usize = 8;

const DEAD_KEY_ACCENTS: [(u32, char); 20] = [
    (0xFE50, '`'),
    (0xFE51, '\u{b4}'),
    (0xFE52, '^'),
    (0xFE53, '~'),
    (0xFE54, '\u{af}'),
    (0xFE55, '\u{2d8}'),
    (0xFE56, '\u{2d9}'),
    (0xFE57, '\u{a8}'),
    (0xFE58, '\u{2da}'),
    (0xFE59, '\u{2dd}'),
    (0xFE5A, '\u{2c7}'),
    (0xFE5B, '\u{b8}'),
    (0xFE5C, '\u{2db}'),
    (0xFE5D, '\u{37a}'),
    (0xFE5E, '\u{309b}'),
    (0xFE5F, '\u{309c}'),
    (0xFE60, '.'),
    (0xFE61, '\u{2c0}'),
    (0xFE64, '\u{1fbf}'),
    (0xFE65, '\u{1ffe}'),
];

const DEAD_KEY_THEN_LETTER_GIVES: [(u32, &str, &str); 14] = [
    (0xFE50, " aeinou", "`\u{e0}\u{e8}\u{ec}\u{1f9}\u{f2}\u{f9}"),
    (
        0xFE51,
        " aceilnorsuyz\u{3b1}\u{3b5}\u{3b7}\u{3b9}\u{3bf}\u{3c5}\u{3c9}",
        "'\u{e1}\u{107}\u{e9}\u{ed}\u{13a}\u{144}\u{f3}\u{155}\u{15b}\u{fa}\u{fd}\u{17a}\
         \u{3ac}\u{3ad}\u{3ae}\u{3af}\u{3cc}\u{3cd}\u{3ce}",
    ),
    (0xFE52, " aceghijosuwy", "^\u{e2}\u{109}\u{ea}\u{11d}\u{125}\u{ee}\u{135}\u{f4}\u{15d}\u{fb}\u{175}\u{177}"),
    (0xFE53, " ainou", "~\u{e3}\u{129}\u{f1}\u{f5}\u{169}"),
    (0xFE54, "aeiou", "\u{101}\u{113}\u{12b}\u{14d}\u{16b}"),
    (0xFE55, "agu", "\u{103}\u{11f}\u{16d}"),
    (0xFE56, "cegz", "\u{10b}\u{117}\u{121}\u{17c}"),
    (0xFE57, " aeiouy\u{3b9}\u{3c5}", "\"\u{e4}\u{eb}\u{ef}\u{f6}\u{fc}\u{ff}\u{3ca}\u{3cb}"),
    (0xFE58, "au", "\u{e5}\u{16f}"),
    (0xFE59, "ou", "\u{151}\u{171}"),
    (0xFE5A, "cdelnrstz", "\u{10d}\u{10f}\u{11b}\u{13e}\u{148}\u{159}\u{161}\u{165}\u{17e}"),
    (0xFE5B, "cs", "\u{e7}\u{15f}"),
    (0xFE5C, "aeiu", "\u{105}\u{119}\u{12f}\u{173}"),
    (0xFE60, "ds", "\u{1e0d}\u{1e63}"),
];

const TYPING_KEYS: [std::ops::RangeInclusive<u16>; 5] = [2..=13, 16..=27, 30..=41, 43..=53, 86..=86];
const SPACE: Press = Press { code: 57, shift: false, altgr: false };
const RIGHT_ALT: u16 = 100;
const ALTGR_SYMBOL: u32 = 0xFE03;
const LEVELS: [(usize, bool, bool); 4] = [(0, false, false), (1, true, false), (2, false, true), (3, true, true)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub code: u16,
    pub shift: bool,
    pub altgr: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    first_code: usize,
    levels: usize,
    symbols: Vec<u32>,
}

impl Keymap {
    pub fn new(first_code: u8, levels: u8, symbols: Vec<u32>) -> Keymap {
        Keymap { first_code: usize::from(first_code), levels: usize::from(levels), symbols }
    }

    pub fn of_desktop() -> Result<Keymap, String> {
        let (server, _) = x11rb::connect(None).map_err(|e| format!("no X server to ask for the layout: {e}"))?;
        let (first, last) = (server.setup().min_keycode, server.setup().max_keycode);
        let keys =
            first_layout(&server, first, last - first + 1).map_err(|e| format!("X didn't give its layout: {e}"))?;
        Ok(Keymap::of_first_layout(first, &keys))
    }

    fn of_first_layout(first: u8, keys: &[KeySymMap]) -> Keymap {
        let symbols = keys.iter().flat_map(|key| {
            let its_own = key.syms.iter().take(usize::from(key.width)).copied();
            its_own.chain(std::iter::repeat(0)).take(LEVELS.len())
        });
        Keymap::new(first, LEVELS.len() as u8, symbols.collect())
    }

    fn symbol(&self, linux_code: u16, level: usize) -> Option<u32> {
        let key = (usize::from(linux_code) + X_CODE_FOR_LINUX_0).checked_sub(self.first_code)?;
        if level >= self.levels {
            return None;
        }
        self.symbols.get(key * self.levels + level).copied()
    }

    pub fn types(&self, linux_code: u16, shift: bool) -> Option<char> {
        character(self.symbol(linux_code, usize::from(shift))?)
    }

    pub fn printed(&self, linux_code: u16) -> Option<char> {
        let alone = self.types(linux_code, false)?;
        Some(match self.types(linux_code, true) {
            // French and Czech keyboards need Shift for these, and the keys are still called 1 to 0
            Some(shifted) if shifted.is_ascii_digit() => shifted,
            Some(shifted) if alone.is_lowercase() && shifted.is_uppercase() => shifted,
            _ => alone,
        })
    }

    fn press(&self, wanted: impl Fn(u32) -> bool) -> Option<Press> {
        let altgr_works = self.symbol(RIGHT_ALT, 0) == Some(ALTGR_SYMBOL);
        LEVELS.iter().filter(|(_, _, altgr)| altgr_works || !altgr).find_map(|&(level, shift, altgr)| {
            let code = TYPING_KEYS.into_iter().flatten().find(|&c| self.symbol(c, level).is_some_and(&wanted))?;
            Some(Press { code, shift, altgr })
        })
    }

    fn press_for(&self, wanted: char) -> Option<Press> {
        if wanted == ' ' { Some(SPACE) } else { self.press(|symbol| Keysym::new(symbol).key_char() == Some(wanted)) }
    }

    pub fn presses(&self, wanted: char) -> Option<Vec<Press>> {
        if let Some(press) = self.press_for(wanted) {
            return Some(vec![press]);
        }
        let small = wanted.to_lowercase().next()?;
        DEAD_KEY_THEN_LETTER_GIVES.iter().find_map(|(dead, letters, composed)| {
            let (letter, _) = letters.chars().zip(composed.chars()).find(|(_, c)| *c == small)?;
            let letter = if small == wanted { letter } else { letter.to_uppercase().next()? };
            Some(vec![self.press(|symbol| symbol == *dead)?, self.press_for(letter)?])
        })
    }
}

/// The older `GetKeyboardMapping` mixes several layouts' symbols in an order that depends on how many there are.
fn first_layout(server: &impl Connection, first: u8, count: u8) -> Result<Vec<KeySymMap>, ReplyError> {
    server.xkb_use_extension(1, 0)?.reply()?;
    let (device, only) = (ID::USE_CORE_KBD.into(), MapPart::KEY_SYMS);
    let (none, no_mods) = (MapPart::from(0u16), VMod::from(0u16));
    let asked =
        server.xkb_get_map(device, only, none, 0, 0, first, count, 0, 0, 0, 0, no_mods, 0, 0, 0, 0, 0, 0)?.reply()?;
    Ok(asked.map.syms_rtrn.unwrap_or_default())
}

fn character(symbol: u32) -> Option<char> {
    let accent = DEAD_KEY_ACCENTS.iter().find(|(dead, _)| *dead == symbol).map(|(_, c)| *c);
    accent.or_else(|| Keysym::new(symbol).key_char()).filter(|c| !c.is_control() && !c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::{DEAD_KEY_THEN_LETTER_GIVES, KeySymMap, Keymap, Press, SPACE};

    #[test]
    fn a_key_types_what_the_layout_says() {
        let map = Keymap::new(8, 2, [vec![0; 2 * 21], vec![0x7A, 0x5A, 0xFE57, 0xFE58, 0x06CA, 0x06EA]].concat());
        assert_eq!((map.types(21, false), map.types(21, true)), (Some('z'), Some('Z')));
        assert_eq!((map.types(22, false), map.types(23, false)), (Some('\u{a8}'), Some('\u{439}')));
        assert_eq!((map.types(1, false), map.types(24, false), map.types(500, true)), (None, None, None));
        assert_eq!(Keymap::new(8, 1, vec![0x61; 40]).types(3, true), None);
        assert_eq!(Keymap::new(8, 0, Vec::new()).types(3, false), None);
    }

    fn german_part() -> Keymap {
        let mut symbols = vec![0; 4 * 128];
        let mut key = |code: usize, levels: [u32; 4]| symbols[4 * (code + 8)..][..4].copy_from_slice(&levels);
        key(16, [0x71, 0x51, 0x40, 0x7D9]);
        key(18, [0x65, 0x45, 0x20AC, 0]);
        key(21, [0x7A, 0x5A, 0x8FB, 0xA5]);
        key(41, [0xFE52, 0xB0, 0x7F2, 0]);
        key(100, [0xFE03, 0, 0, 0]);
        Keymap::new(0, 4, symbols)
    }

    #[test]
    fn a_character_is_typed_with_the_keys_the_layout_has_it_on() {
        let map = german_part();
        let press = |code, shift, altgr| Press { code, shift, altgr };
        assert_eq!(map.presses('z'), Some(vec![press(21, false, false)]));
        assert_eq!(map.presses('Z'), Some(vec![press(21, true, false)]));
        assert_eq!(map.presses('@'), Some(vec![press(16, false, true)]));
        assert_eq!(map.presses('\u{ea}'), Some(vec![press(41, false, false), press(18, false, false)]));
        assert_eq!(map.presses('\u{ca}'), Some(vec![press(41, false, false), press(18, true, false)]));
        assert_eq!(map.presses('^'), Some(vec![press(41, false, false), SPACE]));
        assert_eq!(map.presses(' '), Some(vec![SPACE]));
        assert_eq!((map.presses('\u{e9}'), map.presses('\u{416}')), (None, None));
    }

    #[test]
    fn a_second_layouts_letters_are_not_the_firsts() {
        let key = |width, syms: &[u32]| KeySymMap { kt_index: [0; 4], group_info: 2, width, syms: syms.to_vec() };
        let map = Keymap::of_first_layout(24, &[key(2, &[0x71, 0x51, 0x6CA, 0x6EA]), key(0, &[])]);
        assert_eq!((map.types(16, false), map.types(16, true)), (Some('q'), Some('Q')));
        assert_eq!((map.symbol(16, 2), map.symbol(16, 3), map.types(17, false)), (Some(0), Some(0), None));
    }

    #[test]
    fn without_altgr_only_shift_is_used() {
        let mut map = german_part();
        map.symbols[4 * 108] = 0xFFEA;
        assert_eq!((map.presses('@'), map.presses('Z').map(|p| p.len())), (None, Some(1)));
    }

    #[test]
    fn every_composed_letter_has_its_base() {
        for (dead, letters, composed) in DEAD_KEY_THEN_LETTER_GIVES {
            assert_eq!(letters.chars().count(), composed.chars().count(), "{dead:x}");
        }
    }
}
