use super::plate::{IRect, Place, Shape, layout, qround};
use crate::legend::Legend;
use crate::widgets::cap::Cap;
use std::collections::HashSet;

/// Small enough that a fast drag can't jump over a key.
const STEP: i32 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Paint { to: bool, last: (i32, i32) },
    Box { from: (i32, i32), before: HashSet<String> },
}

pub struct Board {
    pub caps: Vec<(String, Cap)>,
    pub geometry: Vec<Place>,
    shape: Shape,
    pub picked: HashSet<String>,
    pub drag: Option<Drag>,
    pub band: Option<IRect>,
    pub legend: Legend,
    pub absent: HashSet<String>,
    pub has_wheel: bool,
}

impl Board {
    pub fn new() -> Board {
        let mut board = Board {
            caps: Vec::new(),
            geometry: Vec::new(),
            shape: Shape::default(),
            picked: HashSet::new(),
            drag: None,
            band: None,
            legend: Legend::default(),
            absent: HashSet::new(),
            has_wheel: true,
        };
        board.lay_out(Shape::default());
        board
    }

    fn lay_out(&mut self, shape: Shape) {
        let cap = |name: &str| Cap { inert: true, ..Cap::new(&self.legend.label(name)) };
        (self.caps, self.geometry) =
            layout(shape).into_iter().map(|(name, place)| ((name.to_owned(), cap(name)), place)).unzip();
        self.shape = shape;
    }

    pub fn fit(&mut self, shape: Shape) {
        if shape != self.shape {
            self.lay_out(shape);
            self.picked.clear();
            self.end_drag();
        }
    }

    pub fn extent(&self) -> IRect {
        let there = self.caps.iter().zip(&self.geometry).filter(|((name, _), _)| !self.absent.contains(name));
        let bodies: Vec<IRect> = there.map(|(_, place)| place.body).collect();
        let least = |side: fn(&IRect) -> i32| bodies.iter().map(side).min().unwrap_or(0);
        let most = |side: fn(&IRect) -> i32| bodies.iter().map(side).max().unwrap_or(0);
        let (x, y) = (least(|r| r.x), least(|r| r.y));
        IRect { x, y, w: most(|r| r.x + r.w) - x, h: most(|r| r.y + r.h) - y }
    }

    pub fn relabel(&mut self, legend: &Legend) {
        self.legend = legend.clone();
        for (name, cap) in &mut self.caps {
            cap.title = legend.label(name);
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

    pub fn selected(&self) -> Vec<String> {
        self.caps.iter().filter(|(n, _)| self.picked.contains(n)).map(|(n, _)| n.clone()).collect()
    }

    pub fn pick_only(&mut self, wanted: &[String]) {
        self.picked =
            self.caps.iter().filter(|(n, c)| !c.inert && wanted.contains(n)).map(|(n, _)| n.clone()).collect();
    }

    pub fn set_live(&mut self, name: &str, live: bool) {
        self.cap_mut(name).inert = !live;
        if !live {
            self.picked.remove(name);
        }
    }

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
