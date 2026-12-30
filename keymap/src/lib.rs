//! Asked of the X server, which works on Wayland too: the desktop hands its layout to `XWayland`. Only an X window is
//! told which of several layouts is in use, so it's always the first.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::ConnectionExt;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    first_code: usize,
    symbols_per_key: usize,
    symbols: Vec<u32>,
}

impl Keymap {
    pub fn new(first_code: u8, symbols_per_key: u8, symbols: Vec<u32>) -> Keymap {
        Keymap { first_code: usize::from(first_code), symbols_per_key: usize::from(symbols_per_key), symbols }
    }

    pub fn of_desktop() -> Result<Keymap, String> {
        let (server, _) = x11rb::connect(None).map_err(|e| format!("no X server to ask for the layout: {e}"))?;
        let (first, last) = (server.setup().min_keycode, server.setup().max_keycode);
        let asked = server.get_keyboard_mapping(first, last - first + 1).map_err(|e| e.to_string())?;
        let map = asked.reply().map_err(|e| format!("the X server didn't give its layout: {e}"))?;
        Ok(Keymap::new(first, map.keysyms_per_keycode, map.keysyms))
    }

    pub fn types(&self, linux_code: u16, shift: bool) -> Option<char> {
        let key = (usize::from(linux_code) + X_CODE_FOR_LINUX_0).checked_sub(self.first_code)?;
        let column = usize::from(shift);
        if column >= self.symbols_per_key {
            return None;
        }
        character(*self.symbols.get(key * self.symbols_per_key + column)?)
    }
}

fn character(symbol: u32) -> Option<char> {
    let accent = DEAD_KEY_ACCENTS.iter().find(|(dead, _)| *dead == symbol).map(|(_, c)| *c);
    accent.or_else(|| Keysym::new(symbol).key_char()).filter(|c| !c.is_control() && !c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::Keymap;

    #[test]
    fn a_key_types_what_the_layout_says() {
        let map = Keymap::new(8, 2, [vec![0; 2 * 21], vec![0x7A, 0x5A, 0xFE57, 0xFE58, 0x06CA, 0x06EA]].concat());
        assert_eq!((map.types(21, false), map.types(21, true)), (Some('z'), Some('Z')));
        assert_eq!((map.types(22, false), map.types(23, false)), (Some('\u{a8}'), Some('\u{439}')));
        assert_eq!((map.types(1, false), map.types(24, false), map.types(500, true)), (None, None, None));
        assert_eq!(Keymap::new(8, 1, vec![0x61; 40]).types(3, true), None);
        assert_eq!(Keymap::new(8, 0, Vec::new()).types(3, false), None);
    }
}
