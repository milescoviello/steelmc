//! A game's colours on the keyboard, and its frames on the screen: only what changed is sent, and the keyboard's own
//! lighting and screen come back once no game is showing.

use super::screen::Shown;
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

/// Where screen frames go.
pub trait Display {
    fn show(&mut self, shown: &Shown, seconds: f64) -> Result<(), Error>;
    /// Back to the screen's own views.
    fn clear(&mut self) -> Result<(), Error>;
}

/// How long each hand-off to the screen lasts. It's renewed every second while a game shows it, so the screen's own
/// views come back soon after this stops.
pub const HOLD: f64 = 3.0;
const RENEW: f64 = 1.0;

/// A game's frames on the screen: sent when they change, renewed while they stay, cleared once nothing shows.
#[derive(Debug, Default)]
pub struct ScreenPainter {
    shown: Option<Shown>,
    sent: f64,
}

impl ScreenPainter {
    pub fn update(&mut self, shown: Option<Shown>, now: f64, out: &mut dyn Display) -> Result<(), Error> {
        match shown {
            Some(shown) if self.shown.as_ref() != Some(&shown) || now - self.sent >= RENEW => {
                out.show(&shown, HOLD)?;
                (self.shown, self.sent) = (Some(shown), now);
            }
            Some(_) => {}
            None => {
                if self.shown.take().is_some() {
                    out.clear()?;
                }
            }
        }
        Ok(())
    }
}
