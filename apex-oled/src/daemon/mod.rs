//! apex-oledd, the daemon that owns the panel: sources declare a priority and whether they have something to show,
//! and the highest one active wins the screen.

pub mod art;
pub mod config;
pub mod draw;
pub mod game;
pub mod idle;
pub mod input;
pub mod layout;
pub mod nowplaying;
pub mod qwen;
pub mod run;
pub mod sensors;
pub mod service;
pub mod state;
