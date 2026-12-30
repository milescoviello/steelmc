use crate::font::{Font, desktop_font, with_letters};
use crate::legend::{DOTTED_CIRCLE, Legend};
use crate::runner::Runner;
use crate::theme::{add_letters, bold_font};
use eframe::egui::Context;
use steelmc_keymap::Keymap;

pub type Desktop = Box<dyn FnMut() -> Result<Keymap, String> + Send>;

const LAST_LATIN_LETTER: char = '\u{24f}';

pub struct Lettering {
    runner: Runner<Desktop, Lettering>,
    read: Legend,
    pub heard: Option<(Legend, Option<Font>)>,
    waiting: bool,
    unknown: bool,
}

fn font_for(legend: &Legend) -> Option<Font> {
    let mut letters: Vec<char> = legend.letters().into_iter().filter(|c| *c > LAST_LATIN_LETTER).collect();
    if letters.is_empty() {
        return None;
    }
    letters.push(DOTTED_CIRCLE);
    letters.sort_unstable();
    with_letters(&desktop_font().0, &letters).inspect_err(|why| eprintln!("steelmc: {why}")).ok()
}

impl Lettering {
    pub fn new(runner: Runner<Desktop, Lettering>) -> Lettering {
        Lettering { runner, read: Legend::default(), heard: None, waiting: false, unknown: false }
    }

    pub fn look(&mut self) {
        if self.unknown {
            return;
        }
        let known = self.read.clone();
        self.runner.submit(move |desktop| {
            let read = desktop().map(|map| Legend::new(&map));
            let read = read.map(|legend| (legend != known).then(|| (font_for(&legend), legend)));
            Box::new(move |lettering: &mut Lettering| match read {
                Ok(Some((font, legend))) => lettering.heard = Some((legend, font)),
                Ok(None) => {}
                Err(why) => {
                    lettering.unknown = true;
                    eprintln!("steelmc: {why}; keys go by their US names");
                }
            })
        });
    }

    pub fn pump(&mut self) {
        for apply in self.runner.finished() {
            apply(self);
        }
    }

    /// egui has a font it's given from the next frame on, and only then says which letters it can draw.
    pub fn changed(&mut self, ctx: &Context) -> Option<Legend> {
        self.pump();
        if std::mem::take(&mut self.waiting) {
            let font = bold_font();
            let circle = ctx.fonts(|f| f.has_glyph(&font, DOTTED_CIRCLE));
            let can = |c| ctx.fonts(|f| f.has_glyph(&font, c));
            let joins = |c| circle && ctx.fonts(|f| f.glyph_width(&font, c)) < 1.0;
            return Some(self.read.drawn(can, joins));
        }
        if let Some((legend, font)) = self.heard.take() {
            self.read = legend;
            self.waiting = true;
            if let Some(font) = font {
                add_letters(ctx, font);
            }
            ctx.request_repaint();
        }
        None
    }
}
