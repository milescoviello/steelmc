//! The mouse in the keyboard's light: zone colours from the keyboard's thirds, sent only when they change and no more
//! than five times a second.

use apex_analog::mouse_sync::{MouseSync, MouseZones, zones_of};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

type Calls = Rc<RefCell<Vec<String>>>;

struct Mouse {
    calls: Calls,
    reachable: bool,
}

impl MouseZones for Mouse {
    fn set(&mut self, zones: [[u8; 3]; 3]) -> Result<(), String> {
        if !self.reachable {
            return Err("No Aerox 9 Wireless found.".to_owned());
        }
        self.calls.borrow_mut().push(format!("set {zones:?}"));
        Ok(())
    }

    fn own(&mut self) -> Result<(), String> {
        self.calls.borrow_mut().push("own".to_owned());
        Ok(())
    }
}

fn mouse(reachable: bool) -> (MouseSync, Calls) {
    let calls = Calls::default();
    (MouseSync::new(Box::new(Mouse { calls: Rc::clone(&calls), reachable })), calls)
}

#[test]
fn each_zone_is_the_average_of_its_third() {
    // Esc and Tab on the left, H in the middle, Enter on the right
    let shown = BTreeMap::from([(0x29, [255, 0, 0]), (0x2B, [0, 0, 0]), (0x0B, [0, 200, 0]), (0x28, [0, 0, 255])]);
    assert_eq!(zones_of(&shown), [[127, 0, 0], [0, 200, 0], [0, 0, 255]]);
    assert_eq!(zones_of(&BTreeMap::new()), [[0, 0, 0]; 3], "nothing shown: dark");
}

#[test]
fn colours_go_when_they_change_at_most_five_times_a_second() {
    let (mut sync, calls) = mouse(true);
    let red = BTreeMap::from([(0x29, [255, 0, 0])]);
    let blue = BTreeMap::from([(0x29, [0, 0, 255])]);
    sync.update(&red, 0.0);
    sync.update(&red, 0.5);
    sync.update(&blue, 0.6);
    sync.update(&red, 0.7);
    sync.update(&red, 0.9);
    sync.end();
    sync.end();
    let set = |c: [u8; 3]| format!("set {:?}", [c, [0, 0, 0], [0, 0, 0]]);
    assert_eq!(*calls.borrow(), [set([255, 0, 0]), set([0, 0, 255]), set([255, 0, 0]), "own".to_owned()]);
}

#[test]
fn a_mouse_out_of_reach_is_said_once_and_left_alone_at_the_end() {
    let (mut sync, calls) = mouse(false);
    sync.update(&BTreeMap::from([(0x29, [255, 0, 0])]), 0.0);
    sync.update(&BTreeMap::from([(0x29, [0, 255, 0])]), 1.0);
    assert_eq!(sync.trouble.as_deref(), Some("No Aerox 9 Wireless found."));
    sync.end();
    assert!(calls.borrow().is_empty(), "nothing reached it, so there's nothing to put back");
}
