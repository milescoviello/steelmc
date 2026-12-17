//! A game's colours on the keyboard: only the keys that changed are sent, and the keyboard's own lighting comes back
//! once no game is showing.

use crate::lights::Rgb;
use crate::{Error, Keyboard, Link};

/// Where the colours go.
pub trait Colours {
    /// These keys, by HID usage, in these colours.
    fn set(&mut self, keys: &[(u8, Rgb)]) -> Result<(), Error>;
    /// The keyboard's own lighting again.
    fn own(&mut self) -> Result<(), Error>;
}

impl<L: Link> Colours for Keyboard<L> {
    fn set(&mut self, keys: &[(u8, Rgb)]) -> Result<(), Error> {
        self.set_hid_colors(keys)
    }

    fn own(&mut self) -> Result<(), Error> {
        self.clear_colors()
    }
}

#[derive(Debug, Default)]
pub struct Painter {
    shown: Vec<(u8, Rgb)>,
    showing: bool,
}

impl Painter {
    /// Shows `lighting` (None: no game is showing).
    pub fn update(&mut self, lighting: Option<Vec<(u8, Rgb)>>, out: &mut dyn Colours) -> Result<(), Error> {
        match lighting {
            Some(keys) => {
                let changed: Vec<(u8, Rgb)> = keys.into_iter().filter(|key| !self.shown.contains(key)).collect();
                if !changed.is_empty() {
                    out.set(&changed)?;
                    for (hid, rgb) in changed {
                        match self.shown.iter_mut().find(|(k, _)| *k == hid) {
                            Some(key) => key.1 = rgb,
                            None => self.shown.push((hid, rgb)),
                        }
                    }
                }
                self.showing = true;
            }
            None => self.end(out)?,
        }
        Ok(())
    }

    /// Gives the keyboard its own lighting back, if a game was showing.
    pub fn end(&mut self, out: &mut dyn Colours) -> Result<(), Error> {
        if self.showing {
            out.own()?;
        }
        self.shown.clear();
        self.showing = false;
        Ok(())
    }
}
