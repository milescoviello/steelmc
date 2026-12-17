//! `gamesense`: GameSense on 127.0.0.1, lighting the keys and filling the screen from the game showing, until it's
//! turned off.

use super::Context;
use crate::Error;
use crate::gamesense::discovery::{announce, core_props_paths, withdraw};
use crate::gamesense::paint::{Display, Painter, ScreenPainter};
use crate::gamesense::screen::Shown;
use crate::gamesense::serve::Server;
use crate::oled::{Frame, clear, send, send_lines, socket_path};
use std::path::PathBuf;
use std::time::Duration;

/// How often the colours and the screen are worked out and sent.
const FRAME: Duration = Duration::from_millis(33);

/// The screen, through apex-oledd.
struct Oledd(PathBuf);

impl Display for Oledd {
    fn show(&mut self, shown: &Shown, seconds: f64) -> Result<(), Error> {
        match shown {
            Shown::Lines(lines) => send_lines(lines, seconds, &self.0),
            Shown::Picture(data) => send(&Frame { data: data.clone() }, seconds, &self.0),
        }
        .map_err(|e| Error::Apex(format!("Screen events need apex-oledd running ({e}).")))
    }

    fn clear(&mut self) -> Result<(), Error> {
        clear(&self.0).map_err(|e| Error::Apex(format!("Screen events need apex-oledd running ({e}).")))
    }
}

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
    let (mut painter, mut screen, mut oledd) =
        (Painter::default(), ScreenPainter::default(), Oledd(socket_path(&ctx.paths.runtime)));
    let mut screen_said = false;
    let shown = loop {
        if (ctx.interrupted)() {
            break Ok(0);
        }
        if let Err(e) = painter.update(server.lighting(), &mut kb) {
            break Err(e);
        }
        // the keys go on without the screen; that it's missing is said once
        if let Err(e) = screen.update(server.screen(), server.now(), &mut oledd) {
            if !std::mem::replace(&mut screen_said, true) {
                ctx.say(&e.to_string());
            }
        }
        (ctx.sleep)(FRAME);
    };
    withdraw(&written);
    let _ = screen.update(None, server.now(), &mut oledd);
    painter.end(&mut kb)?;
    shown
}
