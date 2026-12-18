//! The PipeWire configuration for what's chosen. It runs in a `pipewire -c` process of its own, so its outputs and
//! filters exist exactly as long as that process does, and nothing is written into PipeWire's own configuration.

use crate::eq::{self, Bands};
use std::fmt::Write;

/// The output apps play game sound to.
pub const GAME: &str = "steelmc.game";
/// The output apps play voice chat to.
pub const CHAT: &str = "steelmc.chat";
/// The output with the EQ.
pub const EQ: &str = "steelmc.eq";
/// The microphone with the EQ.
pub const MIC: &str = "steelmc.mic";

/// The stream that carries an output of this tool's on to the headset. Game's and Chat's volumes are set on theirs.
pub fn carrier(output: &str) -> String {
    format!("{output}.out")
}

/// The stream that takes the microphone's sound into its EQ.
pub const MIC_IN: &str = "steelmc.mic.in";

/// What to make.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The node name of the output everything plays to in the end.
    pub output: String,
    /// Game and Chat outputs.
    pub mix: bool,
    pub eq: Option<Bands>,
    /// The microphone's node name, and its EQ.
    pub mic: Option<(String, Bands)>,
}

impl Plan {
    /// The same plan with every gain at 0: two plans of one shape differ only in what can change while running.
    #[must_use]
    pub fn shape(&self) -> Plan {
        Plan {
            output: self.output.clone(),
            mix: self.mix,
            eq: self.eq.map(|_| [0.0; 10]),
            mic: self.mic.as_ref().map(|(name, _)| (name.clone(), [0.0; 10])),
        }
    }
}

/// The whole configuration file.
pub fn config(plan: &Plan) -> String {
    let mut modules = Vec::new();
    let output = quote(&plan.output);
    if let Some(bands) = &plan.eq {
        modules.push(filter(
            "SteelMC EQ",
            bands,
            "FL FR",
            &format!("node.name = {} node.description = \"SteelMC EQ\" media.class = Audio/Sink", quote(EQ)),
            &format!("node.name = {} {} target.object = {output}", quote(&carrier(EQ)), STAY),
        ));
    }
    if plan.mix {
        let next = if plan.eq.is_some() { quote(EQ) } else { output.clone() };
        for (name, description) in [(GAME, "SteelMC Game"), (CHAT, "SteelMC Chat")] {
            modules.push(format!(
                "    {{ name = libpipewire-module-loopback\n      args = {{\n        audio.position = [ FL FR ]\n        \
                 capture.props = {{ node.name = {} node.description = \"{description}\" media.class = Audio/Sink }}\n        \
                 playback.props = {{ node.name = {} {STAY} target.object = {next} }}\n      }}\n    }}",
                quote(name),
                quote(&carrier(name)),
            ));
        }
    }
    if let Some((mic, bands)) = &plan.mic {
        modules.push(filter(
            "SteelMC mic",
            bands,
            "MONO",
            &format!("node.name = {} {STAY} target.object = {}", quote(MIC_IN), quote(mic)),
            &format!("node.name = {} node.description = \"SteelMC mic\" media.class = Audio/Source", quote(MIC)),
        ));
    }
    format!("{HEAD}context.modules = [\n{BASE}\n{}\n]\n", modules.join("\n"))
}

/// Gains to set on a running EQ: `"band1:Gain" 6.0 ...` for a Props params list.
pub fn gains(bands: &Bands) -> String {
    let mut out = format!("\"preamp:Gain\" {:.1}", eq::preamp(bands));
    for (i, gain) in bands.iter().enumerate() {
        let _ = write!(out, " \"band{}:Gain\" {gain:.1}", i + 1);
    }
    out
}

const HEAD: &str = "context.properties = { log.level = 1 }\n\
context.spa-libs = {\n    audio.convert.* = audioconvert/libspa-audioconvert\n    support.* = support/libspa-support\n}\n";
const BASE: &str = "    { name = libpipewire-module-protocol-native }\n    { name = libpipewire-module-client-node }\n    \
{ name = libpipewire-module-adapter }";
/// A stream to the headset stays with it: when the headset goes, it isn't moved to another output (which could be
/// one of these, a loop).
const STAY: &str = "node.passive = true node.dont-fallback = true node.dont-reconnect = true";

/// A filter-chain module: a preamp and ten peaking bands, once for each channel.
fn filter(description: &str, bands: &Bands, positions: &str, capture: &str, playback: &str) -> String {
    let mut nodes = vec![format!(
        "            {{ type = builtin name = preamp label = bq_highshelf control = {{ Freq = 0.0 Q = 1.0 Gain = {:.1} }} }}",
        eq::preamp(bands)
    )];
    let mut links = Vec::new();
    for (i, (freq, gain)) in eq::FREQUENCIES.iter().zip(bands).enumerate() {
        nodes.push(format!(
            "            {{ type = builtin name = band{} label = bq_peaking control = {{ Freq = {freq:.1} Q = {} Gain = {gain:.1} }} }}",
            i + 1,
            eq::Q
        ));
        let from = if i == 0 { "preamp".to_owned() } else { format!("band{i}") };
        links.push(format!("            {{ output = \"{from}:Out\" input = \"band{}:In\" }}", i + 1));
    }
    let channels = positions.split(' ').count();
    format!(
        "    {{ name = libpipewire-module-filter-chain\n      args = {{\n        node.description = \"{description}\"\n        \
         filter.graph = {{\n          nodes = [\n{}\n          ]\n          links = [\n{}\n          ]\n        }}\n        \
         audio.channels = {channels}\n        audio.position = [ {positions} ]\n        capture.props = {{ {capture} }}\n        \
         playback.props = {{ {playback} }}\n      }}\n    }}",
        nodes.join("\n"),
        links.join("\n"),
    )
}

/// A string for PipeWire's configuration: in quotes, with quotes and backslashes escaped.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}
