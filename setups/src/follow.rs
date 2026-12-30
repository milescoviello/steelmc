use crate::Store;
use crate::mice::Mice;
use std::collections::{HashMap, HashSet};
use steelmc_focus::Window;

#[derive(Default)]
pub struct Follower {
    has: HashMap<String, String>,
    said: HashSet<String>,
}

impl Follower {
    /// A mouse that's asleep refuses its setup, so it's tried again each time, but said only once.
    pub fn look(&mut self, window: &Window, store: &Store, mice: &mut dyn Mice) -> Vec<String> {
        let plugged_in = mice.plugged_in();
        self.has.retain(|id, _| plugged_in.contains(id));
        let mut problems = Vec::new();
        for (id, mouse) in store.mice.iter().filter(|(id, _)| plugged_in.contains(id)) {
            let Some(wanted) = mouse.for_window(window).filter(|name| self.has.get(id).is_none_or(|has| has != name))
            else {
                continue;
            };
            let done = match mouse.setups.get(wanted) {
                Some(setup) => mice.apply(id, setup),
                None => Err(format!("The setup {wanted} is gone.")),
            };
            match done {
                Ok(()) => {
                    self.has.insert(id.clone(), wanted.to_owned());
                    self.said.clear();
                }
                Err(why) if self.said.insert(why.clone()) => problems.push(why),
                Err(_) => {}
            }
        }
        problems
    }

    pub fn setups_changed(&mut self) {
        self.has.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::Follower;
    use crate::mice::Mice;
    use crate::{App, Mouse, Store};
    use serde_json::{Value, json};
    use steelmc_focus::Window;

    const NOTHING: [String; 0] = [];

    struct Fake {
        there: Vec<String>,
        asleep: bool,
        applied: Vec<String>,
    }

    impl Mice for Fake {
        fn plugged_in(&mut self) -> Vec<String> {
            self.there.clone()
        }
        fn current(&mut self, _: &str) -> Result<Value, String> {
            Ok(Value::Null)
        }
        fn apply(&mut self, id: &str, setup: &Value) -> Result<(), String> {
            if self.asleep {
                return Err("It's asleep.".to_owned());
            }
            self.applied.push(format!("{id} {}", setup.as_str().unwrap()));
            Ok(())
        }
    }

    fn start() -> (Follower, Store, Fake) {
        let game = App { app: "game".to_owned(), setup: Some("Fast".to_owned()), ..App::default() };
        let setups = ["Fast", "Desk"].map(|name| (name.to_owned(), json!(name)));
        let mouse = Mouse { setups: setups.into(), apps: vec![game], otherwise: Some("Desk".to_owned()) };
        let store = Store { mice: [("1824".to_owned(), mouse)].into() };
        (Follower::default(), store, Fake { there: vec!["1824".to_owned()], asleep: false, applied: Vec::new() })
    }

    fn app(name: &str) -> Window {
        Window { app: name.to_owned(), title: String::new() }
    }

    #[test]
    fn a_setup_goes_out_once_when_the_app_changes() {
        let (mut follower, store, mut mice) = start();
        for name in ["firefox", "konsole", "game", "game", "firefox"] {
            assert_eq!(follower.look(&app(name), &store, &mut mice), NOTHING);
        }
        assert_eq!(mice.applied, ["1824 Desk", "1824 Fast", "1824 Desk"]);
    }

    #[test]
    fn a_mouse_that_was_away_gets_its_setup_again() {
        let (mut follower, store, mut mice) = start();
        follower.look(&app("game"), &store, &mut mice);
        mice.there.clear();
        follower.look(&app("game"), &store, &mut mice);
        mice.there.push("1824".to_owned());
        follower.look(&app("game"), &store, &mut mice);
        assert_eq!(mice.applied, ["1824 Fast", "1824 Fast"]);
    }

    #[test]
    fn a_mouse_asleep_is_tried_again_and_told_of_once() {
        let (mut follower, store, mut mice) = start();
        mice.asleep = true;
        assert_eq!(follower.look(&app("game"), &store, &mut mice), ["It's asleep."]);
        assert_eq!(follower.look(&app("game"), &store, &mut mice), NOTHING);
        mice.asleep = false;
        follower.look(&app("game"), &store, &mut mice);
        assert_eq!(mice.applied, ["1824 Fast"]);
    }
}
