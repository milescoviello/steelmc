//! steelmc-audio: Game and Chat outputs balanced by a headset's ChatMix dial, and EQ for the headset's output and
//! microphone, made in PipeWire by a process of its own and gone when it stops.

pub mod cli;
pub mod conf;
pub mod eq;
pub mod mix;
pub mod pw;
pub mod runner;
pub mod settings;
pub mod system;
