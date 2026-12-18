//! What PipeWire has, as `pw-dump` gives it: the outputs and microphones, and which SteelSeries device each is on.

use serde_json::Value;

/// SteelSeries' USB vendor ID.
pub const VENDOR: u16 = 0x1038;
/// The start of every node this tool makes.
pub const OURS: &str = "steelmc.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: u32,
    pub name: String,
    pub description: String,
    /// Audio/Sink for an output, Audio/Source for a microphone.
    pub class: String,
    /// The PipeWire device it belongs to, for a sound card's own outputs and inputs.
    pub device: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: u32,
    pub vendor: Option<u16>,
    pub product: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub devices: Vec<Device>,
}

/// The headset found: where to play, where the mic is, and whether it mixes Game and Chat itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headset {
    pub output: Node,
    pub mic: Option<Node>,
    /// Its USB product ID, when it's a SteelSeries device, for reading its ChatMix dial.
    pub product: Option<u16>,
    /// It has an output of its own for each side (Game and Chat), so its dial works without help.
    pub mixes_itself: bool,
}

impl Graph {
    pub fn parse(text: &str) -> Result<Graph, String> {
        let objects: Vec<Value> =
            serde_json::from_str(text).map_err(|e| format!("pw-dump gave something else: {e}"))?;
        let mut graph = Graph::default();
        for object in &objects {
            let Some(id) = object.get("id").and_then(Value::as_u64).and_then(|i| u32::try_from(i).ok()) else {
                continue;
            };
            let props = object.pointer("/info/props").unwrap_or(&Value::Null);
            let text = |key: &str| props.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
            match object.get("type").and_then(Value::as_str) {
                Some("PipeWire:Interface:Node") => graph.nodes.push(Node {
                    id,
                    name: text("node.name"),
                    description: text("node.description"),
                    class: text("media.class"),
                    device: props.get("device.id").and_then(Value::as_u64).and_then(|d| u32::try_from(d).ok()),
                }),
                Some("PipeWire:Interface:Device") => graph.devices.push(Device {
                    id,
                    vendor: usb_id(props.get("device.vendor.id")),
                    product: usb_id(props.get("device.product.id")),
                }),
                _ => {}
            }
        }
        Ok(graph)
    }

    pub fn node(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.name == name)
    }

    /// Outputs (`SINK`) or microphones (`SOURCE`), virtual ones included, not counting this tool's own.
    pub fn of_class<'a>(&'a self, class: &'a str) -> impl Iterator<Item = &'a Node> {
        self.nodes.iter().filter(move |n| {
            let kind = n.class == class || n.class.strip_prefix(class).is_some_and(|rest| rest.starts_with('/'));
            kind && !n.name.starts_with(OURS)
        })
    }

    fn device_of(&self, node: &Node) -> Option<&Device> {
        self.devices.iter().find(|d| Some(d.id) == node.device)
    }

    fn is_steelseries(&self, node: &Node) -> bool {
        self.device_of(node).is_some_and(|d| d.vendor == Some(VENDOR))
    }

    /// The output named, while it's there.
    fn named_output(&self, name: &str) -> Result<&Node, String> {
        self.of_class(SINK)
            .find(|n| n.name == name)
            .ok_or_else(|| format!("The output {name} isn't there now. `steelmc-audio list` shows the ones that are."))
    }

    /// A SteelSeries headset's output. One that mixes in hardware has a Chat output too: the other one is taken.
    fn headset_output(&self) -> Result<&Node, String> {
        let mut ours = self.of_class(SINK).filter(|n| self.is_steelseries(n));
        let first = ours.next().ok_or_else(|| {
            "No SteelSeries headset output is there now. Plug it in, or pick another output with \
             `steelmc-audio output NAME` (`steelmc-audio list` shows them)."
                .to_owned()
        })?;
        Ok(std::iter::once(first).chain(ours).find(|n| !n.name.contains("chat")).unwrap_or(first))
    }

    /// The headset to work with: the output and mic named, or else a SteelSeries device's.
    pub fn headset(&self, output: Option<&str>, mic: Option<&str>) -> Result<Headset, String> {
        let output = output.map_or_else(|| self.headset_output(), |name| self.named_output(name))?;
        let same_device = |n: &&Node| n.device.is_some() && n.device == output.device;
        let mic = match mic {
            Some(name) => self.of_class(SOURCE).find(|n| n.name == name),
            None => self
                .of_class(SOURCE)
                .find(same_device)
                .or_else(|| self.of_class(SOURCE).find(|n| self.is_steelseries(n))),
        };
        Ok(Headset {
            output: output.clone(),
            mic: mic.cloned(),
            product: self.device_of(output).filter(|d| d.vendor == Some(VENDOR)).and_then(|d| d.product),
            mixes_itself: self.of_class(SINK).filter(same_device).count() > 1,
        })
    }
}

pub const SINK: &str = "Audio/Sink";
pub const SOURCE: &str = "Audio/Source";

/// `0x1038`, as PipeWire writes USB IDs.
fn usb_id(value: Option<&Value>) -> Option<u16> {
    let text = value?.as_str()?;
    u16::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump() -> String {
        serde_json::json!([
            {"id": 3, "type": "PipeWire:Interface:Device", "info": {"props": {"device.vendor.id": "0x1038", "device.product.id": "0x12c4"}}},
            {"id": 4, "type": "PipeWire:Interface:Node", "info": {"props": {"node.name": "chat", "media.class": "Audio/Sink", "device.id": 3}}},
            {"id": 5, "type": "PipeWire:Interface:Node", "info": {"props": {"node.name": "game", "media.class": "Audio/Sink", "device.id": 3}}},
            {"id": 6, "type": "PipeWire:Interface:Node", "info": {"props": {"node.name": "steelmc.game", "media.class": "Audio/Sink"}}},
            {"id": 7, "type": "PipeWire:Interface:Node", "info": {"props": {"node.name": "loose_mic", "media.class": "Audio/Source/Virtual"}}},
            {"id": 8, "type": "PipeWire:Interface:Link", "info": {}},
        ])
        .to_string()
    }

    #[test]
    fn the_headset_its_ids_and_whether_it_mixes_itself() {
        let graph = Graph::parse(&dump()).unwrap();
        let headset = graph.headset(None, None).unwrap();
        assert_eq!((headset.output.id, headset.product, headset.mixes_itself), (5, Some(0x12c4), true));
        assert_eq!(headset.mic, None);
        let chosen = graph.headset(Some("chat"), Some("loose_mic")).unwrap();
        assert_eq!((chosen.output.id, chosen.mic.map(|m| m.id)), (4, Some(7)));
        assert!(graph.headset(Some("steelmc.game"), None).unwrap_err().contains("isn't there now"));
        assert!(Graph::parse("{").is_err());
        assert!(Graph::default().headset(None, None).unwrap_err().starts_with("No SteelSeries"));
    }
}
