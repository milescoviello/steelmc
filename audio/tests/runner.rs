//! The runner against a stand-in PipeWire and headset.

use serde_json::{Value, json};
use steelmc_audio::conf::{self, Plan};
use steelmc_audio::eq::OUTPUT_PRESETS;
use steelmc_audio::mix::Mix;
use steelmc_audio::runner::{GRAPH_EVERY, NOTHING, Next, Runner, World};
use steelmc_audio::settings::Settings;

/// PipeWire with a headset on device 40, and whatever the running config makes once it has started.
struct Fake {
    settings: Settings,
    /// The headset: (USB product, its sinks' names).
    headset: Option<(u16, Vec<&'static str>)>,
    started: Vec<String>,
    running: bool,
    stops: usize,
    props: Vec<(u32, String)>,
    dial: Result<Option<Mix>, String>,
    said: Vec<String>,
    state: Value,
}

impl Fake {
    fn new(product: u16, sinks: Vec<&'static str>) -> Fake {
        Fake {
            settings: Settings { on: true, ..Settings::default() },
            headset: Some((product, sinks)),
            started: Vec::new(),
            running: false,
            stops: 0,
            props: Vec::new(),
            dial: Ok(None),
            said: Vec::new(),
            state: Value::Null,
        }
    }
}

fn node(id: u32, name: &str, class: &str, device: Option<u32>) -> Value {
    let mut props = json!({"node.name": name, "node.description": format!("{name} here"), "media.class": class});
    if let Some(device) = device {
        props["device.id"] = json!(device);
    }
    json!({"id": id, "type": "PipeWire:Interface:Node", "info": {"props": props}})
}

impl World for Fake {
    fn settings(&mut self) -> Result<Settings, String> {
        Ok(self.settings.clone())
    }

    fn dump(&mut self) -> Result<String, String> {
        let mut objects = vec![node(1, "speakers", "Audio/Sink", Some(2))];
        objects.push(
            json!({"id": 2, "type": "PipeWire:Interface:Device", "info": {"props": {"device.vendor.id": "0x8086"}}}),
        );
        if let Some((product, sinks)) = &self.headset {
            objects.push(json!({"id": 40, "type": "PipeWire:Interface:Device",
                "info": {"props": {"device.vendor.id": "0x1038", "device.product.id": format!("0x{product:04x}")}}}));
            for (i, name) in sinks.iter().enumerate() {
                objects.push(node(41 + i as u32, name, "Audio/Sink", Some(40)));
            }
            objects.push(node(49, "headset_mic", "Audio/Source", Some(40)));
        }
        if self.running {
            for (id, name) in [(60, conf::carrier(conf::GAME)), (61, conf::carrier(conf::CHAT))] {
                objects.push(node(id, &name, "Stream/Output/Audio", None));
            }
            objects.push(node(62, conf::EQ, "Audio/Sink", None));
            objects.push(node(63, conf::MIC, "Audio/Source", None));
        }
        Ok(Value::Array(objects).to_string())
    }

    fn set_props(&mut self, node: u32, props: &str) -> Result<(), String> {
        self.props.push((node, props.to_owned()));
        Ok(())
    }

    fn start(&mut self, config: &str) -> Result<(), String> {
        self.started.push(config.to_owned());
        self.running = true;
        Ok(())
    }

    fn stop(&mut self) {
        self.running = false;
        self.stops += 1;
    }

    fn running(&mut self) -> bool {
        self.running
    }

    fn dial(&mut self, _product: u16) -> Result<Option<Mix>, String> {
        self.dial.clone()
    }

    fn say(&mut self, line: &str) {
        self.said.push(line.to_owned());
    }

    fn report(&mut self, state: &Value) {
        self.state = state.clone();
    }
}

fn ticks(runner: &mut Runner, world: &mut Fake, n: u64) {
    for _ in 0..n {
        assert_eq!(runner.tick(world), Next::Go);
    }
}

fn volumes(game: f64, chat: f64) -> Vec<(u32, String)> {
    let v = |x: f64| format!("{{ channelVolumes = [ {x:.6} {x:.6} ] }}");
    vec![(60, v(game)), (61, v(chat))]
}

#[test]
fn it_plays_to_the_headset_and_follows_its_dial() {
    let mut world = Fake::new(0x2202, vec!["alsa_output.nova"]);
    world.dial = Ok(Some(Mix { game: 100, chat: 50 }));
    let mut runner = Runner::default();
    ticks(&mut runner, &mut world, 2);
    assert_eq!(world.started.len(), 1);
    assert!(world.started[0].contains("target.object = \"alsa_output.nova\""));
    assert_eq!(world.props, volumes(1.0, 0.125));
    assert_eq!(world.state["mix"], "dial");
    assert_eq!(world.said, ["Playing to alsa_output.nova here."]);

    world.props.clear();
    world.dial = Ok(Some(Mix { game: 0, chat: 100 }));
    ticks(&mut runner, &mut world, 2);
    assert_eq!(world.props, volumes(0.0, 1.0));

    // the headset turned off: the balance set by hand takes over
    world.props.clear();
    world.dial = Ok(None);
    world.settings.balance = -100;
    ticks(&mut runner, &mut world, 2);
    assert_eq!(world.props, volumes(1.0, 0.0));
    assert_eq!(world.state["mix"], "balance");
    assert_eq!(world.started.len(), 1);

    // a dial that can't be read says why, once, and the balance applies
    world.dial = Err("No permission for /dev/hidraw3.".into());
    ticks(&mut runner, &mut world, 4);
    assert_eq!(world.state["dial_error"], "No permission for /dev/hidraw3.");
    let told = world.said.iter().filter(|l| l.starts_with("The headset's dial can't be read")).count();
    assert_eq!(told, 1);
    world.dial = Ok(Some(Mix { game: 100, chat: 100 }));
    ticks(&mut runner, &mut world, 2);
    assert_eq!(world.state["dial_error"], Value::Null);
}

#[test]
fn a_headset_that_mixes_itself_plays_to_its_game_side_and_its_dial_is_left_alone() {
    let mut world = Fake::new(0x12c4, vec!["alsa_output.arctis.stereo-chat", "alsa_output.arctis.stereo-game"]);
    world.dial = Ok(Some(Mix { game: 10, chat: 10 }));
    let mut runner = Runner::default();
    ticks(&mut runner, &mut world, 2);
    assert!(world.started[0].contains("target.object = \"alsa_output.arctis.stereo-game\""));
    assert_eq!(world.props, volumes(1.0, 1.0));
    assert_eq!(world.state["mix"], "the headset");
}

#[test]
fn gains_change_while_running_and_a_new_shape_restarts() {
    let mut world = Fake::new(0x2202, vec!["nova"]);
    world.settings.eq = Some(OUTPUT_PRESETS[1].1);
    let mut runner = Runner::default();
    ticks(&mut runner, &mut world, 2);
    assert_eq!(world.started.len(), 1);
    assert!(world.started[0].contains("target.object = \"steelmc.eq\""));
    assert!(world.props.iter().all(|(node, _)| *node != 62), "the config already has the gains");

    world.settings.eq = Some(OUTPUT_PRESETS[2].1);
    ticks(&mut runner, &mut world, 1);
    assert_eq!(world.props.last(), Some(&(62, format!("{{ params = [ {} ] }}", conf::gains(&OUTPUT_PRESETS[2].1)))));
    assert_eq!(world.started.len(), 1);

    world.settings.mix = false;
    ticks(&mut runner, &mut world, 1);
    assert_eq!((world.started.len(), world.stops), (2, 1));
    assert!(!world.started[1].contains(conf::GAME));
}

#[test]
fn without_a_headset_it_waits_and_starts_when_one_comes() {
    let mut world = Fake::new(0x2202, vec!["nova"]);
    let headset = world.headset.take();
    let mut runner = Runner::default();
    ticks(&mut runner, &mut world, 1);
    assert_eq!(world.started, Vec::<String>::new());
    assert!(world.said[0].starts_with("No SteelSeries headset output"));
    world.headset = headset;
    ticks(&mut runner, &mut world, GRAPH_EVERY);
    assert_eq!(world.started.len(), 1);
    // and it goes when the headset does
    world.headset = None;
    ticks(&mut runner, &mut world, GRAPH_EVERY);
    assert!(!world.running);
    assert_eq!(world.state["running"], false);
}

#[test]
fn a_process_that_ends_is_started_again() {
    let mut world = Fake::new(0x2202, vec!["nova"]);
    let mut runner = Runner::default();
    ticks(&mut runner, &mut world, 2);
    world.running = false;
    ticks(&mut runner, &mut world, GRAPH_EVERY);
    assert_eq!(world.started.len(), 2);
    assert!(world.said.iter().any(|l| l.starts_with("The PipeWire process ended")));
}

#[test]
fn with_everything_off_nothing_runs_and_off_stops_it() {
    let mut world = Fake::new(0x2202, vec!["nova"]);
    world.settings.mix = false;
    let mut runner = Runner::default();
    ticks(&mut runner, &mut world, 1);
    assert_eq!(world.started, Vec::<String>::new());
    assert_eq!(world.said, [NOTHING]);

    world.settings.mic_eq = Some([1.0; 10]);
    ticks(&mut runner, &mut world, 1);
    assert!(world.started[0].contains("target.object = \"headset_mic\""));
    world.settings.on = false;
    assert_eq!(runner.tick(&mut world), Next::Stop);
    assert!(!world.running);
}

#[test]
fn the_config_escapes_names_and_chains_each_part() {
    let plan =
        Plan { output: "out \"x\"\\".into(), mix: true, eq: Some([0.0; 10]), mic: Some(("mic".into(), [3.0; 10])) };
    let text = conf::config(&plan);
    assert!(text.contains("target.object = \"out \\\"x\\\"\\\\\""));
    assert_eq!(text.matches("libpipewire-module-loopback").count(), 2);
    assert_eq!(text.matches("libpipewire-module-filter-chain").count(), 2);
    assert!(text.contains("label = bq_highshelf control = { Freq = 0.0 Q = 1.0 Gain = -3.0 }"));
    assert_eq!(text.matches("bq_peaking").count(), 20);
    assert_eq!(text.matches('{').count(), text.matches('}').count());
    assert_eq!(text.matches('[').count(), text.matches(']').count());
}
