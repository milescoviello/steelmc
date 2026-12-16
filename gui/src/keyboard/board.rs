//! The keys on screen and which are picked: a click flips one, a drag paints across keys, a drag from an empty spot
//! boxes them. The keyboard page and the controller window each have one.

use super::plate::{IRect, area, key_label, layout, qround};
use crate::widgets::cap::Cap;
use std::collections::HashSet;

/// Pixels between checks along a drag, so a fast one can't jump over a key.
const STEP: i32 = 6;

/// A drag across the plate: painting keys on (or off) as it goes, or a box from an empty spot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Paint { to: bool, last: (i32, i32) },
    Box { from: (i32, i32), before: HashSet<String> },
}

pub struct Board {
    pub caps: Vec<(String, Cap)>,
    pub geometry: Vec<IRect>,
    pub picked: HashSet<String>,
    pub drag: Option<Drag>,
    /// The box being dragged, while there is one.
    pub band: Option<IRect>,
}

impl Board {
    /// Every key, none of them pickable until something says which have sensors.
    pub fn new() -> Board {
        let keys = layout();
        Board {
            caps: keys
                .iter()
                .map(|(name, ..)| ((*name).to_owned(), Cap { inert: true, ..Cap::new(&key_label(name)) }))
                .collect(),
            geometry: keys.iter().map(|&(_, x, y, w, h)| area(x, y, w, h)).collect(),
            picked: HashSet::new(),
            drag: None,
            band: None,
        }
    }

    pub fn cap(&self, name: &str) -> &Cap {
        &self.caps.iter().find(|(n, _)| n == name).expect("a key on the plate").1
    }

    pub fn cap_mut(&mut self, name: &str) -> &mut Cap {
        &mut self.caps.iter_mut().find(|(n, _)| n == name).expect("a key on the plate").1
    }

    pub fn names(&self) -> Vec<String> {
        self.caps.iter().map(|(n, _)| n.clone()).collect()
    }

    /// The keys picked, in the plate's order.
    pub fn selected(&self) -> Vec<String> {
        self.caps.iter().filter(|(n, _)| self.picked.contains(n)).map(|(n, _)| n.clone()).collect()
    }

    /// Pick exactly these, of the keys that can be picked.
    pub fn pick_only(&mut self, wanted: &[String]) {
        self.picked =
            self.caps.iter().filter(|(n, c)| !c.inert && wanted.contains(n)).map(|(n, _)| n.clone()).collect();
    }

    /// A key that can (or can't) be picked; one that can't is unpicked.
    pub fn set_live(&mut self, name: &str, live: bool) {
        self.cap_mut(name).inert = !live;
        if !live {
            self.picked.remove(name);
        }
    }

    /// A click on a key flips it; false for a key that can't be picked.
    pub fn toggle(&mut self, name: &str) -> bool {
        if self.cap(name).inert {
            return false;
        }
        if !self.picked.remove(name) {
            self.picked.insert(name.to_owned());
        }
        true
    }

    fn cap_at(&self, point: (i32, i32)) -> Option<String> {
        let found = self.caps.iter().zip(&self.geometry).find(|((_, cap), rect)| !cap.inert && rect.contains(point));
        found.map(|((name, _), _)| name.clone())
    }

    fn set_picked(&mut self, name: &str, on: bool) -> bool {
        if self.picked.contains(name) == on {
            return false;
        }
        if on {
            self.picked.insert(name.to_owned());
        } else {
            self.picked.remove(name);
        }
        true
    }

    /// A press: on a key, painting starts (unpicking, if the key was picked), and true; elsewhere a box starts.
    pub fn begin_drag(&mut self, point: (i32, i32)) -> bool {
        if let Some(name) = self.cap_at(point) {
            let to = !self.picked.contains(&name);
            self.drag = Some(Drag::Paint { to, last: point });
            self.set_picked(&name, to);
            return true;
        }
        self.drag = Some(Drag::Box { from: point, before: self.picked.clone() });
        false
    }

    /// The pointer moved on: true when the picks changed.
    pub fn continue_drag(&mut self, point: (i32, i32)) -> bool {
        match self.drag.clone() {
            Some(Drag::Paint { to, last }) => {
                let delta = (point.0 - last.0, point.1 - last.1);
                let steps = ((delta.0.abs() + delta.1.abs()) / STEP).max(1);
                let mut changed = false;
                for i in 1..=steps {
                    let f = f64::from(i) / f64::from(steps);
                    let at = (last.0 + qround(f64::from(delta.0) * f), last.1 + qround(f64::from(delta.1) * f));
                    if let Some(name) = self.cap_at(at) {
                        changed |= self.set_picked(&name, to);
                    }
                }
                self.drag = Some(Drag::Paint { to, last: point });
                changed
            }
            Some(Drag::Box { from, before }) => self.box_to(from, &before, point),
            None => false,
        }
    }

    fn box_to(&mut self, from: (i32, i32), before: &HashSet<String>, point: (i32, i32)) -> bool {
        let band = IRect::between(from, point);
        self.band = Some(band);
        let mut changed = false;
        for i in 0..self.caps.len() {
            if self.caps[i].1.inert {
                continue;
            }
            let name = self.caps[i].0.clone();
            let on = before.contains(&name) || self.geometry[i].intersects(&band);
            changed |= self.set_picked(&name, on);
        }
        changed
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
        self.band = None;
    }
}

impl Default for Board {
    fn default() -> Board {
        Board::new()
    }
}
