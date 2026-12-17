//! `gamesense`: GameSense on 127.0.0.1, lighting the keys from the game showing, until it's turned off.

use super::Context;
use crate::Error;
use crate::gamesense::discovery::{announce, core_props_paths, withdraw};
use crate::gamesense::paint::Painter;
use crate::gamesense::serve::Server;
use std::path::PathBuf;
use std::time::Duration;

/// How often the colours are worked out and sent.
const FRAME: Duration = Duration::from_millis(33);

pub fn gamesense(ctx: &mut Context, port: u16) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    let server = Server::start(port)?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let written = home.map(|h| announce(&core_props_paths(&h), server.address())).unwrap_or_default();
    let prefixes = if written.len() == 1 { "1 prefix".to_owned() } else { format!("{} prefixes", written.len()) };
    ctx.say(&format!(
        "GameSense is on {}. Games under Wine and Proton were told where in {prefixes}; a game started before this \
         needs restarting to find it.",
        server.address()
    ));
    let mut painter = Painter::default();
    let shown = loop {
        if (ctx.interrupted)() {
            break Ok(0);
        }
        if let Err(e) = painter.update(server.lighting(), &mut kb) {
            break Err(e);
        }
        (ctx.sleep)(FRAME);
    };
    withdraw(&written);
    painter.end(&mut kb)?;
    shown
}
