//! The commands that draw text: `text`, `pipe`, `marquee` and `watch`, and `info`, which reports what text needs.

use super::{Common, Fail, Sink, World, ask};
use crate::panel::{HEIGHT, WIDTH, find_device, framing};
use crate::picture::{Picture, Pixels};
use crate::text::{Align, Canvas, FALLBACK_FAMILIES, Faces, FontChain, FontConfig, primary_font, render_lines};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use steelmc_common::{Json, py_g};
use steelmc_hid::Transport;
use steelmc_hid::freetype::Text;

/// Asks the loaded text engine for raqm's version.
pub type RaqmVersion<'a> = Box<dyn Fn(&Text) -> Option<String> + 'a>;

/// Where text comes from: font folders, fontconfig, and the text engine's version for `info`.
pub struct Fonts<'a> {
    /// Folders the primary DejaVu face is looked for in.
    pub dirs: Vec<PathBuf>,
    /// Runs fontconfig (fc-query, fc-match) and returns what it printed.
    pub fontconfig: Box<FontConfig<'a>>,
    /// raqm's version, as `info` reports it.
    pub raqm_version: RaqmVersion<'a>,
}

fn engine() -> Result<Text, Fail> {
    Text::load().map_err(|e| Fail(format!("apex-oled: drawing text needs FreeType and raqm: {e}")))
}

fn chain<'t, 'f>(text: &'t Text, fonts: &'f Fonts<'_>, size: i64) -> Result<FontChain<'t, 'f>, Fail> {
    let Some(path) = primary_font(&fonts.dirs) else {
        return Err(Fail("apex-oled: no DejaVu Sans Bold font found: install your distro's DejaVu fonts".to_owned()));
    };
    let size = u32::try_from(size)
        .ok()
        .filter(|s| *s > 0)
        .ok_or_else(|| Fail(format!("apex-oled: {size} isn't a font size")))?;
    let faces = std::rc::Rc::new(Faces::new(&path, &FALLBACK_FAMILIES, &*fonts.fontconfig));
    FontChain::new(text, faces, size).map_err(|e| Fail(format!("apex-oled: {e}")))
}

fn align(common: &Common) -> Align {
    match common.align.as_str() {
        "center" => Align::Center,
        "right" => Align::Right,
        _ => Align::Left,
    }
}

fn picture(canvas: &Canvas) -> Picture {
    Picture {
        width: canvas.width,
        height: canvas.height,
        pixels: Pixels::One(canvas.pixels.iter().map(|p| u8::from(*p) * 255).collect()),
    }
}

/// Shows a few lines, vertically centred, holding the screen for `secs` through the daemon.
fn show_lines<T: Transport>(
    sink: &mut Sink<T>,
    font: &FontChain<'_, '_>,
    lines: &[String],
    secs: f64,
    common: &Common,
    world: &mut World<'_, T>,
) -> Result<(), Fail> {
    let canvas = render_lines(font, lines, align(common)).map_err(|e| Fail(format!("apex-oled: {e}")))?;
    sink.show(&picture(&canvas), secs, common, world)
}

/// `list[:n]`, as Python slices.
fn head(list: &[String], n: i64) -> &[String] {
    let len = list.len() as i64;
    let end = if n >= 0 { n.min(len) } else { (len + n).max(0) };
    &list[..end as usize]
}

/// `list[-n:]`, as Python slices: all of it when n is 0.
fn tail(list: &[String], n: i64) -> &[String] {
    let len = list.len() as i64;
    let start = if n > 0 { (len - n).max(0) } else { (-n).min(len) };
    &list[start as usize..]
}

pub(super) fn lines<T: Transport>(
    sink: &mut Sink<T>,
    lines: &[String],
    secs: f64,
    common: &Common,
    world: &mut World<'_, T>,
) -> Result<(), Fail> {
    with_font(common, world, |font, world| show_lines(sink, font, lines, secs, common, world))
}

/// Fonts to hold in the world while the real ones are lent out to a command.
fn placeholder() -> Fonts<'static> {
    Fonts { dirs: Vec::new(), fontconfig: Box::new(|_| None), raqm_version: Box::new(|_| None) }
}

/// Runs `body` with a font chain at the command's size, the world's fonts lent to it.
fn with_font<T: Transport>(
    common: &Common,
    world: &mut World<'_, T>,
    body: impl FnOnce(&FontChain<'_, '_>, &mut World<'_, T>) -> Result<(), Fail>,
) -> Result<(), Fail> {
    let text = engine()?;
    let fonts = std::mem::replace(&mut world.fonts, placeholder());
    let result = chain(&text, &fonts, common.size).and_then(|font| body(&font, world));
    world.fonts = fonts;
    result
}

/// One line of input with the line break gone; universal newlines, as Python reads stdin.
fn read_line(input: &mut dyn BufRead) -> Option<String> {
    let mut line = Vec::new();
    loop {
        let buffer = input.fill_buf().ok()?;
        let Some(&byte) = buffer.first() else {
            return (!line.is_empty()).then(|| String::from_utf8_lossy(&line).into_owned());
        };
        input.consume(1);
        match byte {
            b'\n' => break,
            b'\r' => {
                if input.fill_buf().ok().and_then(|b| b.first().copied()) == Some(b'\n') {
                    input.consume(1);
                }
                break;
            }
            _ => line.push(byte),
        }
    }
    Some(String::from_utf8_lossy(&line).into_owned())
}

/// Streams stdin to the screen: a rolling tail of the last lines, or (frames) each block of lines up to a blank line.
pub(super) fn pipe<T: Transport>(
    sink: &mut Sink<T>,
    frames: bool,
    common: &Common,
    world: &mut World<'_, T>,
) -> Result<(), Fail> {
    // outlive one update, so the frame doesn't lapse back to the daemon between lines
    let hold = common.notify.max(30.0);
    let most = common.lines_per_frame;
    with_font(common, world, |font, world| {
        let mut buffer: Vec<String> = Vec::new();
        while let Some(line) = read_line(&mut *world.input) {
            if frames {
                if line.is_empty() {
                    if !buffer.is_empty() {
                        show_lines(sink, font, head(&buffer, most), hold, common, world)?;
                        buffer.clear();
                    }
                    continue;
                }
                buffer.push(line);
            } else {
                buffer.push(line);
                buffer = tail(&buffer, most).to_vec();
                show_lines(sink, font, &buffer, hold, common, world)?;
            }
        }
        if frames && !buffer.is_empty() {
            show_lines(sink, font, head(&buffer, most), hold, common, world)?;
        }
        Ok(())
    })
}

/// Scrolls a long string right to left until interrupted, or once.
pub(super) fn marquee<T: Transport>(
    sink: &mut Sink<T>,
    text: &str,
    delay: f64,
    step: i64,
    once: bool,
    common: &Common,
    world: &mut World<'_, T>,
) -> Result<(), Fail> {
    (world.catch_signals)();
    let shown = format!("{text}   {}", if once { "" } else { text });
    with_font(common, world, |font, world| {
        let length = font.length(&shown).map_err(|e| Fail(format!("apex-oled: {e}")))?;
        let width = length.trunc() as i64 + WIDTH as i64;
        let mut strip = Canvas::new(usize::try_from(width).unwrap_or(0), HEIGHT);
        let y = (HEIGHT as i64 - common.size).div_euclid(2);
        font.draw(&mut strip, WIDTH as f64, y, &shown).map_err(|e| Fail(format!("apex-oled: {e}")))?;
        let mut x = 0;
        loop {
            sink.show(&picture(&strip.crop(x, WIDTH)), (delay * 4.0).max(1.0), common, world)?;
            x += step;
            if x + WIDTH as i64 >= width {
                if once {
                    return Ok(());
                }
                x = 0;
            }
            world.clock.sleep(delay);
            if (world.interrupted)() {
                return Ok(());
            }
        }
    })
}

/// Python's `str.splitlines()`.
fn split_lines(text: &str) -> Vec<String> {
    let breaks = |c: char| {
        matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}')
    };
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(breaks) {
        lines.push(rest[..at].to_owned());
        let width =
            if rest[at..].starts_with("\r\n") { 2 } else { rest[at..].chars().next().map_or(1, char::len_utf8) };
        rest = &rest[at + width..];
    }
    if !rest.is_empty() {
        lines.push(rest.to_owned());
    }
    lines
}

/// Runs a shell command every `interval` seconds and shows what it printed.
pub(super) fn watch<T: Transport>(
    sink: &mut Sink<T>,
    command: &str,
    interval: f64,
    common: &Common,
    world: &mut World<'_, T>,
) -> Result<(), Fail> {
    (world.catch_signals)();
    let hold = (interval * 3.0).max(5.0);
    with_font(common, world, |font, world| {
        loop {
            let printed = (world.shell)(command);
            let lines = split_lines(printed.trim_matches(crate::text::is_space));
            show_lines(sink, font, head(&lines, common.lines_per_frame), hold, common, world)?;
            world.clock.sleep(interval);
            if (world.interrupted)() {
                return Ok(());
            }
        }
    })
}

/// What the panel, the text engine and the daemon are up to.
pub(super) fn info<T: Transport>(sink: &Sink<T>, world: &mut World<'_, T>, out: &mut dyn Write) {
    let text = Text::load().ok();
    let scalable = primary_font(&world.fonts.dirs).is_some() && text.is_some();
    let status = ask(world, &[("cmd", "status".into())]);
    let (path, report) = match &sink.panel {
        Some(panel) => (Some(panel.path.clone()), Some(panel.report_len)),
        None => find_device(&world.hidraw).map_or((None, None), |(p, n, _)| (Some(p), Some(n))),
    };
    let mut lines = vec![
        format!("device      : {}", path.map_or_else(|| "None".to_owned(), |p| p.display().to_string())),
        format!("panel       : {WIDTH}x{HEIGHT}, 1bpp, page-major (SSD1306 order)"),
    ];
    let header =
        report.and_then(framing).map_or_else(|| "?".to_owned(), |(head, _)| steelmc_hid::hex(head).to_uppercase());
    let length = report.map_or_else(|| "None".to_owned(), |n| n.to_string());
    lines.push(format!("report      : {length}-byte feature report, header {header}"));
    lines.push(format!(
        "truetype    : {}",
        if scalable { "yes" } else { "NO - no DejaVu Sans Bold font found, or FreeType and raqm aren't installed" }
    ));
    let raqm = text.as_ref().map(|t| (world.fonts.raqm_version)(t).unwrap_or_default());
    lines.push(match raqm {
        Some(version) => format!("shaping     : raqm {version}"),
        None => "shaping     : none - raqm isn't installed".to_owned(),
    });
    lines.extend(daemon_lines(status.as_ref()));
    let _ = writeln!(out, "{}", lines.join("\n"));
}

fn daemon_lines(status: Option<&Json>) -> Vec<String> {
    let Some(status) = status else {
        return vec!["daemon      : not running (CLI writes straight to the panel)".to_owned()];
    };
    let field = |key: &str| status.get(key).filter(|v| v.truthy());
    if let Some(error) = field("device_error") {
        // the daemon is alive but has no panel to draw on
        return vec![
            "daemon      : running, but CANNOT REACH THE PANEL".to_owned(),
            format!("              {}", error.py_str()),
        ];
    }
    let blanked = match field("blank_reason") {
        Some(why) => format!(" (blanked: {})", why.py_str()),
        None => " (blanked)".to_owned(),
    };
    let source = status.get("source").map_or_else(|| "None".to_owned(), Json::py_repr);
    let mut lines = vec![format!(
        "daemon      : running, showing {source}{}",
        if field("blanked").is_some() { blanked.as_str() } else { "" }
    )];
    if let Some(mode) = field("forced_mode") {
        lines.push(format!("              PINNED to {} - nothing else can take the screen", mode.py_repr()));
        lines.push("              release with: apex-oled mode auto".to_owned());
    }
    let sources: Vec<String> =
        status.get("sources").and_then(Json::as_list).unwrap_or_default().iter().map(Json::py_str).collect();
    lines.push(format!("              active sources: {}", sources.join(", ")));
    if let Some(afk) = status.get("afk") {
        let number = |key: &str| afk.get(key).and_then(Json::as_f64).unwrap_or_default();
        lines.push(if !afk.truthy() {
            "              afk blanking off (afk_minutes = 0)".to_owned()
        } else if !afk.get("watching").is_some_and(Json::truthy) {
            "              afk: never blanks - no readable input device (not in the input group?)".to_owned()
        } else {
            let watching = afk.get("watching").map(Json::py_str).unwrap_or_default();
            format!(
                "              afk: dark after {} min without input; last input {:.0}s ago ({watching} devices)",
                py_g(number("afk_after") / 60.0),
                number("idle_for")
            )
        });
    }
    lines.push("              CLI frames route through it; --direct to bypass".to_owned());
    lines
}

#[cfg(test)]
mod tests {
    use super::{head, split_lines, tail};

    #[test]
    fn slices_like_python() {
        let list: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(head(&list, 2), ["a", "b"]);
        assert_eq!(head(&list, -1), ["a", "b"]);
        assert_eq!(tail(&list, 2), ["b", "c"]);
        assert_eq!(tail(&list, 0), ["a", "b", "c"]);
        assert_eq!(tail(&list, -1), ["b", "c"]);
        assert_eq!(split_lines("a\r\nb\rc\n"), ["a", "b", "c"]);
    }
}
