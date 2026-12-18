//! The running process: it keeps PipeWire's outputs in line with the settings and the headset, and Game and Chat in
//! line with the dial. Each tick reads the settings; PipeWire's graph is looked at every few ticks, and at once when
//! something changed.

use crate::conf::{self, Plan};
use crate::eq::Bands;
use crate::mix::Mix;
use crate::pw::{Graph, Headset};
use crate::settings::Settings;
use serde_json::{Value, json};

/// Everything the runner reads and changes, so tests can stand in for PipeWire and the headset.
pub trait World {
    /// The settings as saved now.
    fn settings(&mut self) -> Result<Settings, String>;
    /// What PipeWire has, as `pw-dump` prints it.
    fn dump(&mut self) -> Result<String, String>;
    /// Sets a node's Props, written as `pw-cli set-param` takes them.
    fn set_props(&mut self, node: u32, props: &str) -> Result<(), String>;
    /// Starts a PipeWire process with this configuration.
    fn start(&mut self, config: &str) -> Result<(), String>;
    /// Ends it, which takes away everything it made.
    fn stop(&mut self);
    /// Whether it's still running.
    fn running(&mut self) -> bool;
    /// The ChatMix dial of the SteelSeries device with this product ID: none when it has no dial or is off, an error
    /// when it can't be read.
    fn dial(&mut self, product: u16) -> Result<Option<Mix>, String>;
    /// A line for the log.
    fn say(&mut self, line: &str);
    /// What `steelmc-audio status` shows.
    fn report(&mut self, state: &Value);
}

/// Ticks between looks at PipeWire's graph while nothing changes.
pub const GRAPH_EVERY: u64 = 8;
/// Ticks between reads of the dial.
pub const DIAL_EVERY: u64 = 2;
/// What's said when everything is turned off but the process itself.
pub const NOTHING: &str = "Game and Chat and both EQs are off, so there's nothing to do.";

#[derive(Debug, Default)]
pub struct Runner {
    tick: u64,
    settings: Option<Settings>,
    headset: Option<Headset>,
    /// What the PipeWire process was started with, with the gains set on it since.
    plan: Option<Plan>,
    /// Its nodes, once PipeWire shows them.
    nodes: Option<Nodes>,
    /// The volumes set on Game and Chat.
    mix: Option<Mix>,
    /// The gains set on the EQs.
    eq: Option<Bands>,
    mic_eq: Option<Bands>,
    dial: Option<Mix>,
    /// Why the dial can't be read, while it can't.
    dial_error: Option<String>,
    /// The last line said, so each is said once.
    note: String,
    state: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Nodes {
    game: u32,
    chat: u32,
    eq: u32,
    mic: u32,
}

/// What to do after a tick.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Go,
    /// The settings say off: everything made is gone.
    Stop,
}

impl Runner {
    pub fn tick(&mut self, world: &mut dyn World) -> Next {
        self.tick += 1;
        let settings = match world.settings() {
            Ok(settings) => settings,
            Err(e) => {
                self.say(world, &e);
                match self.settings.clone() {
                    Some(last) => last,
                    None => return Next::Go,
                }
            }
        };
        if !settings.on {
            self.end(world);
            return Next::Stop;
        }
        if self.plan.is_some() && !world.running() {
            self.end(world);
            self.say(world, "The PipeWire process ended: starting it again.");
        }
        let changed = self.settings.as_ref() != Some(&settings);
        let waiting = self.plan.is_some() && self.nodes.is_none();
        if changed || waiting || self.tick % GRAPH_EVERY == 1 {
            self.look(world, &settings);
        }
        self.settings = Some(settings);
        self.apply(world);
        self.report(world);
        Next::Go
    }

    /// Ends the PipeWire process, if one runs.
    pub fn end(&mut self, world: &mut dyn World) {
        if self.plan.take().is_some() {
            world.stop();
        }
        self.nodes = None;
        self.mix = None;
        self.eq = None;
        self.mic_eq = None;
    }

    /// Finds the headset and starts what the settings ask for, or finds what was started.
    fn look(&mut self, world: &mut dyn World, settings: &Settings) {
        let graph = match world.dump().and_then(|text| Graph::parse(&text)) {
            Ok(graph) => graph,
            Err(e) => return self.say(world, &e),
        };
        let headset = match graph.headset(settings.output.as_deref(), settings.mic.as_deref()) {
            Ok(headset) => headset,
            Err(e) => {
                self.end(world);
                self.headset = None;
                return self.say(world, &e);
            }
        };
        let plan = Plan {
            output: headset.output.name.clone(),
            mix: settings.mix,
            eq: settings.eq,
            mic: settings.mic_eq.zip(headset.mic.as_ref()).map(|(bands, mic)| (mic.name.clone(), bands)),
        };
        let description = headset.output.description.clone();
        self.headset = Some(headset);
        if !plan.mix && plan.eq.is_none() && plan.mic.is_none() {
            self.end(world);
            return self.say(world, NOTHING);
        }
        if self.plan.as_ref().is_none_or(|p| p.shape() != plan.shape()) {
            self.end(world);
            if let Err(e) = world.start(&conf::config(&plan)) {
                return self.say(world, &e);
            }
            self.say(world, &format!("Playing to {description}."));
            self.eq = plan.eq;
            self.mic_eq = plan.mic.as_ref().map(|(_, bands)| *bands);
        }
        self.plan = Some(plan);
        if self.nodes.is_none() {
            self.nodes = self.plan.as_ref().and_then(|plan| Nodes::find(&graph, plan));
        }
    }

    /// Sets Game's and Chat's volumes and the EQs' gains where they changed.
    fn apply(&mut self, world: &mut dyn World) {
        let (Some(plan), Some(nodes), Some(settings)) = (self.plan.clone(), self.nodes, self.settings.clone()) else {
            return;
        };
        if plan.mix {
            let product = self.headset.as_ref().filter(|h| !h.mixes_itself).and_then(|h| h.product);
            if self.tick % DIAL_EVERY == 0 || self.mix.is_none() {
                match product.map(|p| world.dial(p)).transpose() {
                    Ok(dial) => (self.dial, self.dial_error) = (dial.flatten(), None),
                    Err(e) => {
                        self.dial = None;
                        if self.dial_error.as_ref() != Some(&e) {
                            world.say(&format!(
                                "The headset's dial can't be read, so the balance set here applies: {e}"
                            ));
                        }
                        self.dial_error = Some(e);
                    }
                }
            }
            let mix = self.dial.unwrap_or_else(|| Mix::from_balance(settings.balance));
            if self.mix != Some(mix) {
                let volume = |percent| format!("{{ channelVolumes = [ {0:.6} {0:.6} ] }}", Mix::amplitude(percent));
                let set = world
                    .set_props(nodes.game, &volume(mix.game))
                    .and_then(|()| world.set_props(nodes.chat, &volume(mix.chat)));
                match set {
                    Ok(()) => self.mix = Some(mix),
                    Err(e) => self.say(world, &e),
                }
            }
        }
        for (wanted, node, set) in
            [(plan.eq, nodes.eq, &mut self.eq), (plan.mic.map(|m| m.1), nodes.mic, &mut self.mic_eq)]
        {
            if let Some(bands) = wanted.filter(|b| *set != Some(*b)) {
                match world.set_props(node, &format!("{{ params = [ {} ] }}", conf::gains(&bands))) {
                    Ok(()) => *set = Some(bands),
                    Err(e) => {
                        world.say(&e);
                        self.note = e;
                    }
                }
            }
        }
    }

    fn report(&mut self, world: &mut dyn World) {
        let headset = self.headset.as_ref();
        let mix = match (&self.plan, headset) {
            (Some(plan), Some(h)) if plan.mix && h.mixes_itself => "the headset",
            (Some(plan), _) if plan.mix && self.dial.is_some() => "dial",
            (Some(plan), _) if plan.mix => "balance",
            _ => "off",
        };
        let state = json!({
            "running": self.plan.is_some(),
            "output": headset.map(|h| &h.output.description),
            "output_name": headset.map(|h| &h.output.name),
            "mic": headset.and_then(|h| h.mic.as_ref()).map(|m| &m.description),
            "mix": mix,
            "game": self.mix.map(|m| m.game),
            "chat": self.mix.map(|m| m.chat),
            "dial_error": self.dial_error,
            "note": self.note,
        });
        if state != self.state {
            world.report(&state);
            self.state = state;
        }
    }

    fn say(&mut self, world: &mut dyn World, line: &str) {
        if self.note != line {
            world.say(line);
            line.clone_into(&mut self.note);
        }
    }
}

impl Nodes {
    /// The nodes of what `plan` makes, once PipeWire has every one; the ones it doesn't make are 0.
    fn find(graph: &Graph, plan: &Plan) -> Option<Nodes> {
        let id = |wanted: bool, name: &str| if wanted { graph.node(name).map(|n| n.id) } else { Some(0) };
        Some(Nodes {
            game: id(plan.mix, &conf::carrier(conf::GAME))?,
            chat: id(plan.mix, &conf::carrier(conf::CHAT))?,
            eq: id(plan.eq.is_some(), conf::EQ)?,
            mic: id(plan.mic.is_some(), conf::MIC)?,
        })
    }
}
