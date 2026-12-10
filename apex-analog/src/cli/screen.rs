//! Full-screen drawing that leaves the terminal as it was. Keys pressed meanwhile are thrown away, not run at the
//! prompt afterwards.

use crate::Error;
use rustix::termios::{
    LocalModes, OptionalActions, QueueSelector, Termios, tcflush, tcgetattr, tcgetwinsize, tcsetattr,
};
use std::io::Write;

pub struct Screen {
    saved: Termios,
    out: std::io::Stdout,
}

impl Screen {
    /// Takes over the terminal: no echo, no line editing, the alternate screen, no cursor.
    pub fn open() -> Result<Screen, Error> {
        let stdin = rustix::stdio::stdin();
        let saved = tcgetattr(stdin).map_err(|e| Error::Apex(format!("Can't set up the terminal: {e}")))?;
        let mut quiet = saved.clone();
        quiet.local_modes.remove(LocalModes::ECHO | LocalModes::ICANON);
        tcsetattr(stdin, OptionalActions::Now, &quiet)
            .map_err(|e| Error::Apex(format!("Can't set up the terminal: {e}")))?;
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x1b[?1049h\x1b[?25l");
        let _ = out.flush();
        Ok(Screen { saved, out })
    }

    /// Columns and rows.
    pub fn size(&self) -> (usize, usize) {
        tcgetwinsize(&self.out).map_or((80, 24), |w| (usize::from(w.ws_col), usize::from(w.ws_row)))
    }

    pub fn draw(&self, lines: &[String]) {
        let mut out = self.out.lock();
        let _ = write!(out, "\x1b[H{}\x1b[K\x1b[J", lines.join("\x1b[K\n"));
        let _ = out.flush();
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let mut out = self.out.lock();
        let _ = out.write_all(b"\x1b[?25h\x1b[?1049l");
        let _ = out.flush();
        let stdin = rustix::stdio::stdin();
        let _ = tcflush(stdin, QueueSelector::IFlush);
        let _ = tcsetattr(stdin, OptionalActions::Now, &self.saved);
    }
}
