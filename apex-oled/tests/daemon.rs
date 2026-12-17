//! Every call recorded from the Python apex-oledd's building blocks (before it was removed) must return the same here.

use apex_oled::daemon::art::{self, Grey};
use apex_oled::daemon::config;
use apex_oled::daemon::draw::{compose, draw_bar, otsu_threshold, tile_score};
use apex_oled::daemon::game::{Game, MangoHud};
use apex_oled::daemon::idle;
use apex_oled::daemon::input::{Caps, Hotkeys, Presence, SYSFS_INPUT, is_input, wanted};
use apex_oled::daemon::layout::{
    Align, Fonts, break_units, draw_centered, draw_right, fit, layout_text, line_height, render_lines, row_steps,
    text_width, wrap,
};
use apex_oled::daemon::nowplaying::{Lyrics, Video, in_gap, thumbnail};
use apex_oled::daemon::qwen::{Qwen, Servers, View, short_secs, si_k};
use apex_oled::daemon::sensors::{Gpu, Host, Sensors, Slow};
use apex_oled::panel::{HEIGHT, WIDTH, pack};
use apex_oled::text::{Canvas, FontChain, FontConfig};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use steelmc_hid::freetype::{FontError, Text};
use steelmc_hid::turbojpeg::{JpegError, decode_jpeg};
use steelmc_hid::{hex, unhex};

fn fonts_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts")
}

fn pictures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures")
}

/// A music player state as the recording wrote it, its pictures and fonts where they are here.
fn state_text(state: &Value) -> String {
    state
        .to_string()
        .replace("$PICTURES", &pictures_dir().to_string_lossy())
        .replace("$FONTS", &fonts_dir().to_string_lossy())
}

/// Writes the music player's state (or removes it, for null), last changed at `modified`.
fn write_state(path: &Path, state: &Value, modified: f64) {
    match state {
        Value::Null => {
            let _ = std::fs::remove_file(path);
        }
        Value::String(raw) => std::fs::write(path, raw).unwrap(),
        state => std::fs::write(path, state_text(state)).unwrap(),
    }
    if path.exists() {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(epoch_seconds(modified)).unwrap();
    }
}

/// A time `secs` from the epoch, before it when negative.
fn epoch_seconds(secs: f64) -> std::time::SystemTime {
    let span = std::time::Duration::from_secs_f64(secs.abs());
    if secs < 0.0 { std::time::UNIX_EPOCH - span } else { std::time::UNIX_EPOCH + span }
}

/// A made-up computer with these files.
fn host_with(files: &Value) -> TestHost {
    let host = TestHost::default();
    place(&host, files);
    host
}

/// The calls about input devices: capability bitmaps, which devices count, hotkeys, and absence.
fn input(call: &str, a: &Value) -> Value {
    let node = || format!("{SYSFS_INPUT}/{}", a["node"].as_str().unwrap());
    match call {
        "evdev_caps" => {
            let caps = Caps::read(&host_with(&a["files"]), &node(), a["what"].as_str().unwrap());
            json!((0..1024).filter(|n| caps.has(*n)).collect::<Vec<_>>())
        }
        "presence_wanted" => {
            let ignore: Vec<String> = a["ignore"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect();
            json!(wanted(&host_with(&a["files"]), &node(), &ignore))
        }
        "hotkeys" => {
            let mut config = config::defaults();
            let pairs = a["bindings"].as_array().unwrap().iter();
            let bindings = pairs
                .map(|p| (p[0].as_str().unwrap().to_owned(), steelmc_common::Json::parse(&p[1].to_string()).unwrap()));
            let mut hotkeys = config.get("hotkeys").cloned().unwrap();
            hotkeys.insert("modifier", steelmc_common::Json::parse(&a["modifier"].to_string()).unwrap());
            hotkeys.insert("bindings", steelmc_common::Json::Obj(bindings.collect()));
            config.insert("hotkeys", hotkeys);
            let mut keys = Hotkeys::new(&config);
            let fired = keys.feed(&unhex(a["stream"].as_str().unwrap()).unwrap());
            json!({"modifier": keys.modifier, "bindings": keys.bindings, "fired": fired})
        }
        "find_keyboard" => json!(Hotkeys::find_keyboard(&host_with(&a["files"]))),
        "is_input" => json!(is_input(&unhex(a["data"].as_str().unwrap()).unwrap())),
        _ => presence(&host_with(&a["files"])),
    }
}

/// Absence over the recorded run of scans and reads, with FIFOs standing in for the device nodes.
fn presence(host: &TestHost) -> Value {
    use rustix::fs::{CWD, FileType, Mode, OFlags};
    let dev = scratch("dev");
    let shown = dev.to_string_lossy().into_owned();
    let mut p = Presence::new(
        5.0,
        &["ydotoold".to_owned(), "passthrough".to_owned(), "sunshine".to_owned()],
        100.0,
        SYSFS_INPUT,
        &dev,
    );
    let (mut logs, mut results, mut writers) = (Vec::new(), Vec::new(), BTreeMap::new());
    let mut note = |p: &Presence, logs: &mut Vec<String>, now: f64, step: &str, input: Option<bool>| {
        let mut done = json!({
            "step": step,
            "watching": p.nodes().iter().map(|n| n.replace(&shown, "$DEV")).collect::<Vec<_>>(),
            "logs": logs.iter().map(|l| l.replace(&shown, "$DEV")).collect::<Vec<_>>(),
            "away": p.away(now),
            "idle_for": steelmc_common::py_round(now - p.last_input, 3),
        });
        if let Some(input) = input {
            done["input"] = json!(input);
        }
        results.push(done);
        logs.clear();
    };
    let mut writer = |node: &str| {
        let fd = rustix::fs::open(dev.join(node), OFlags::WRONLY | OFlags::NONBLOCK, Mode::empty()).unwrap();
        writers.insert(node.to_owned(), fd);
    };
    let event = |kind: u16, code: u16, value: i32| {
        let mut e = vec![0u8; 16];
        e.extend(kind.to_ne_bytes());
        e.extend(code.to_ne_bytes());
        e.extend(value.to_ne_bytes());
        e
    };
    let syn = event(0, 0, 0);
    p.scan(host, 100.0, &mut logs);
    note(&p, &mut logs, 100.0, "scan, no nodes", None);
    for name in host.children(SYSFS_INPUT) {
        rustix::fs::mknodat(CWD, dev.join(&name), FileType::Fifo, Mode::from(0o600), 0).unwrap();
    }
    p.scan(host, 103.0, &mut logs);
    for node in ["event3", "event17", "event26"] {
        writer(node);
    }
    note(&p, &mut logs, 103.0, "scan, nodes made", None);
    p.scan(host, 150.0, &mut logs);
    note(&p, &mut logs, 150.0, "scan again", None);
    rustix::io::write(&writers["event26"], &[event(1, 30, 1), syn.clone()].concat()).unwrap();
    let hit = p.drain(&mut logs);
    note(&p, &mut logs, 150.0, "drain a keypress", Some(hit));
    rustix::io::write(&writers["event17"], &[event(1, 30, 2), syn].concat()).unwrap();
    let hit = p.drain(&mut logs);
    note(&p, &mut logs, 150.0, "drain autorepeat", Some(hit));
    note(&p, &mut logs, 403.0, "five minutes on", None);
    writers.remove("event26");
    rustix::io::write(&writers["event3"], &event(2, 0, 4)).unwrap();
    let hit = p.drain(&mut logs);
    note(&p, &mut logs, 403.0, "unplug and motion", Some(hit));
    p.scan(host, 404.0, &mut logs);
    note(&p, &mut logs, 404.0, "rescan finds it again", None);
    drop(writers);
    let _ = std::fs::remove_dir_all(&dev);
    json!(results)
}

/// Every number as a float, since the Python keeps whole ones as ints.
fn floats(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(items) => Value::Array(items.iter().map(floats).collect()),
        Value::Object(pairs) => Value::Object(pairs.iter().map(|(k, v)| (k.clone(), floats(v))).collect()),
        other => other.clone(),
    }
}

/// The view as the Python's dict has it.
fn view_json(view: &View) -> Value {
    let prefill = view.prefill.as_ref().map(|p| {
        json!({"frac": p.frac, "done": p.done, "total": p.total, "rate": p.rate, "eta": p.eta, "elapsed": p.elapsed})
    });
    let gpu = view.gpu.as_ref().map(|g| serde_json::from_str::<Value>(&g.dumps()).unwrap());
    floats(&json!({
        "backend": view.backend, "up": view.up, "broken": view.broken, "state": view.state, "prefill": prefill,
        "live_tps": view.live_tps, "last_tps": view.last_tps, "gpu": gpu, "ctx": view.ctx.map(|(u, t)| [u, t]),
    }))
}

/// A page or command output as recorded: null for none, a string as it is, anything else as its JSON.
fn answer(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(raw) => Some(raw.clone()),
        other => Some(other.to_string()),
    }
}

/// The model view over its recorded timeline: polls, whether it's active, and what it draws.
fn qwen(a: &Value, fonts: &Fonts<'_, '_>) -> Result<Value, FontError> {
    let config = config_with(&json!({"qwen": a["config"]}));
    let host = TestHost::default();
    let (mut servers, mut shown) = (Servers::default(), Qwen::default());
    let mut results = Vec::new();
    for step in a["steps"].as_array().unwrap() {
        host.now.set(step[0].as_f64().unwrap());
        let answers = &step[1];
        for (url, page) in answers["pages"].as_object().into_iter().flatten() {
            host.pages.borrow_mut().insert(url.clone(), answer(page));
        }
        if let Some(procs) = answers["procs"].as_object() {
            host.files.borrow_mut().retain(|path, _| !path.starts_with("/proc/"));
            for (pid, cmdline) in procs {
                host.files.borrow_mut().insert(format!("/proc/{pid}/cmdline"), cmdline.as_str().unwrap().to_owned());
            }
        }
        if let Some(status) = answers.get("status") {
            let argv = vec!["qwen-status".to_owned(), "--json".to_owned()];
            host.commands.borrow_mut().push((argv, answer(status)));
        }
        let mut done = serde_json::Map::new();
        for action in step[2].as_array().unwrap() {
            let now = host.now.get();
            let result = match action.as_str().unwrap() {
                "poll" => {
                    let view = servers.poll(&host, &config);
                    let recorded = view.as_ref().map_or(Value::Null, view_json);
                    shown.set(view, now);
                    json!([recorded, shown.next_poll()])
                }
                "active" => json!(shown.active(now, &config)),
                _ => json!(shown.render(&config, fonts)?.map(|c| frame(&c))),
            };
            done.insert(action.as_str().unwrap().to_owned(), result);
        }
        results.push(Value::Object(done));
    }
    Ok(json!(results))
}

/// Writes MangoHud logs into `folder`: name -> [text, modified], or null to remove one.
fn write_logs(folder: &Path, logs: &Value) {
    for (name, entry) in logs.as_object().into_iter().flatten() {
        let path = folder.join(name);
        if entry.is_null() {
            std::fs::remove_file(path).unwrap();
            continue;
        }
        std::fs::write(&path, entry[0].as_str().unwrap()).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(epoch_seconds(entry[1].as_f64().unwrap())).unwrap();
    }
}

/// The config with sections changed, as the recording changed them.
fn config_with(changes: &Value) -> steelmc_common::Json {
    let mut config = config::defaults();
    for (section, values) in changes.as_object().into_iter().flatten() {
        let mut merged = config.get(section).cloned().unwrap();
        for (key, value) in values.as_object().unwrap() {
            merged.insert(key, steelmc_common::Json::parse(&value.to_string()).unwrap());
        }
        config.insert(section, merged);
    }
    config
}

/// `count` frames of noise from `seed` on, packed, as the recording wrote a video.
fn frames(count: u64, seed: u64) -> Vec<[u8; apex_oled::panel::FB_LEN]> {
    (seed..seed + count).map(|s| pack(&noise(s).pixels)).collect()
}

/// fontconfig's recorded answers about the test fonts.
fn fontconfig() -> Box<FontConfig<'static>> {
    let shown = fonts_dir().to_string_lossy().into_owned();
    let text = std::fs::read_to_string(fonts_dir().join("fontconfig.json")).expect("answers");
    let answers: Vec<(Vec<String>, String)> = serde_json::from_str::<Vec<(Vec<String>, String)>>(&text)
        .expect("json")
        .into_iter()
        .map(|(argv, out)| (argv.iter().map(|a| a.replace("$FONTS", &shown)).collect(), out.replace("$FONTS", &shown)))
        .collect();
    Box::new(move |argv: &[&str]| {
        let found = answers.iter().find(|(want, _)| want.iter().map(String::as_str).eq(argv.iter().copied()));
        Some(found.map(|(_, out)| out.clone()).unwrap_or_default())
    })
}

/// A 1-bit picture from its packed rows, MSB first, as Pillow's tobytes() keeps them.
fn canvas(data: &[u8], width: usize, height: usize) -> Canvas {
    let mut c = Canvas::new(width, height);
    let stride = width.div_ceil(8);
    for y in 0..height {
        for x in 0..width {
            c.set(x as i64, y as i64, data[y * stride + x / 8] >> (7 - x % 8) & 1 == 1);
        }
    }
    c
}

/// The noise pictures the recording drew on, from Python's random with the same seed.
fn noise(seed: u64) -> Canvas {
    let data = python_random_bytes(seed, WIDTH / 8 * HEIGHT);
    canvas(&data, WIDTH, HEIGHT)
}

/// `bytes(random.Random(seed).randrange(256) for _ in range(n))`, by Python's Mersenne Twister.
fn python_random_bytes(seed: u64, n: usize) -> Vec<u8> {
    let mut mt = MersenneTwister::seeded(seed);
    // randrange(256) draws 9 bits (256's bit length) and draws again when they're 256 or more
    (0..n)
        .map(|_| {
            loop {
                let r = mt.next_u32() >> 23;
                if r < 256 {
                    break r as u8;
                }
            }
        })
        .collect()
}

/// MT19937 as Python seeds it from an integer (init_by_array with the seed's 32-bit words).
struct MersenneTwister {
    state: [u32; 624],
    index: usize,
}

impl MersenneTwister {
    fn seeded(seed: u64) -> MersenneTwister {
        let mut mt = MersenneTwister { state: [0; 624], index: 624 };
        mt.state[0] = 19_650_218;
        for i in 1..624 {
            let prev = mt.state[i - 1];
            mt.state[i] = 1_812_433_253u32.wrapping_mul(prev ^ (prev >> 30)).wrapping_add(i as u32);
        }
        let key: Vec<u32> = if seed == 0 { vec![0] } else { vec![seed as u32] };
        let (mut i, mut j) = (1usize, 0usize);
        for _ in 0..624.max(key.len()) {
            let prev = mt.state[i - 1];
            mt.state[i] = (mt.state[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_664_525))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                mt.state[0] = mt.state[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..623 {
            let prev = mt.state[i - 1];
            mt.state[i] = (mt.state[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                mt.state[0] = mt.state[623];
                i = 1;
            }
        }
        mt.state[0] = 0x8000_0000;
        mt
    }

    fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            for k in 0..624 {
                let y = (self.state[k] & 0x8000_0000) | (self.state[(k + 1) % 624] & 0x7fff_ffff);
                self.state[k] = self.state[(k + 397) % 624] ^ (y >> 1) ^ if y & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }
}

fn frame(c: &Canvas) -> Value {
    Value::from(hex(&pack(&c.pixels)))
}

fn run(call: &str, a: &Value, fonts: &Fonts<'_, '_>) -> Result<Value, FontError> {
    let s = || a["s"].as_str().unwrap_or_default();
    let int = |k: &str| a[k].as_i64().unwrap_or_default();
    let font = || -> Result<Rc<FontChain<'_, '_>>, FontError> { fonts.get(int("size") as u32) };
    Ok(match call {
        "break_units" => json!(break_units(s()).iter().map(|(p, j)| vec![p.as_str(), j]).collect::<Vec<_>>()),
        "text_width" => json!(text_width(s(), &*font()?)?),
        "line_height" => json!(line_height(&*font()?)?),
        "wrap" => json!(wrap(s(), int("avail"), &*font()?, int("lines") as usize)?),
        "fit" => json!(fit(s(), int("avail"), &*font()?)?),
        "row_steps" => json!(row_steps(&*font()?, int("count"), int("height"))?),
        "layout_text" => {
            let sizes: Vec<u32> = a["sizes"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
            let found = layout_text(s(), int("width"), int("height"), fonts, &sizes, int("max_lines"))?;
            json!(found.map(|(rows, size, lh)| json!([rows, size, lh])))
        }
        "render_lines" => {
            let lines: Vec<String> =
                a["lines"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
            let align = match a["align"].as_str() {
                Some("center") => Align::Center,
                Some("right") => Align::Right,
                _ => Align::Left,
            };
            frame(&render_lines(&lines, align, &*font()?)?)
        }
        "draw_centered" => {
            let mut c = Canvas::new(WIDTH, HEIGHT);
            draw_centered(&mut c, int("y"), s(), &*font()?, int("x0"), int("x1"))?;
            frame(&c)
        }
        "draw_right" => {
            let mut c = Canvas::new(WIDTH, HEIGHT);
            draw_right(&mut c, int("right"), int("y"), s(), &*font()?)?;
            frame(&c)
        }
        "draw_bar" => {
            let mut c = a["noise"].as_u64().map_or_else(|| Canvas::new(WIDTH, HEIGHT), noise);
            let b: Vec<i64> = a["box"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            draw_bar(&mut c, (b[0], b[1], b[2], b[3]), a["frac"].as_f64()).expect("a valid box");
            frame(&c)
        }
        "compose" => {
            let shifted = compose(
                &noise(7),
                a["now"].as_f64().unwrap(),
                a["radius"].as_f64().unwrap(),
                a["period"].as_f64().unwrap(),
            );
            frame(&shifted)
        }
        "otsu_threshold" => {
            let histogram: Vec<u64> = a["histogram"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
            json!(otsu_threshold(&histogram))
        }
        "tile_score" => {
            let tile =
                canvas(&unhex(a["tile"].as_str().unwrap()).unwrap(), int("width") as usize, int("height") as usize);
            json!(tile_score(&tile))
        }
        "unsharp_mask" | "autocontrast" | "equalize" | "thumbnail" | "lyrics" | "in_gap" | "lyrics_active"
        | "video" => music(call, a, fonts)?,
        "qwen" => qwen(a, fonts)?,
        "evdev_caps" | "presence_wanted" | "hotkeys" | "find_keyboard" | "is_input" | "presence" => input(call, a),
        "si_k" => json!(si_k(a["n"].as_f64().unwrap())),
        "short_secs" => json!(short_secs(a["secs"].as_f64().unwrap())),
        "mangohud" => {
            let folder = scratch("mangohud");
            let mut mangohud = MangoHud::new(folder.clone());
            let steps = a["steps"].as_array().unwrap();
            json!(
                steps
                    .iter()
                    .map(|step| {
                        write_logs(&folder, &step[1]);
                        let fps = mangohud.read(step[0].as_f64().unwrap());
                        let mut names: Vec<String> = std::fs::read_dir(&folder)
                            .unwrap()
                            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                            .collect();
                        names.sort();
                        json!([fps, names])
                    })
                    .collect::<Vec<_>>()
            )
        }
        "sensors" => sensors(a, fonts)?,
        "loop" => run_loop(a, fonts)?,
        "load_config" => {
            let folder = std::env::temp_dir().join(format!("apex-oledd-config-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.join("config.toml");
            let _ = std::fs::remove_file(&path);
            if let Some(text) = a["toml"].as_str() {
                std::fs::write(&path, text).unwrap();
            }
            serde_json::from_str(&config::load(&path).dumps()).unwrap()
        }
        other => panic!("no such call {other}"),
    })
}

/// The calls about the music views and their cover art.
fn music(call: &str, a: &Value, fonts: &Fonts<'_, '_>) -> Result<Value, FontError> {
    let int = |k: &str| a[k].as_i64().unwrap_or_default();
    Ok(match call {
        "unsharp_mask" | "autocontrast" | "equalize" => {
            let grey = Grey {
                width: int("width") as usize,
                height: int("height") as usize,
                pixels: unhex(a["grey"].as_str().unwrap()).unwrap(),
            };
            let out = match call {
                "unsharp_mask" => art::unsharp_mask(&grey, 1.0, 150),
                "autocontrast" => art::autocontrast(&grey),
                _ => art::equalize(&grey),
            };
            json!(hex(&out.pixels))
        }
        "thumbnail" => {
            let path = pictures_dir().join(a["picture"].as_str().unwrap());
            let tile = thumbnail(&path, int("side") as usize, a["mode"].as_str().unwrap());
            json!(tile.map(|t| hex(&bits(&t))))
        }
        "lyrics" => lyrics(a, fonts)?,
        "in_gap" => {
            let lyrics: Vec<(f64, String)> = a["lyrics"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| (l[0].as_f64().unwrap(), l[1].as_str().unwrap().to_owned()))
                .collect();
            json!(in_gap(&lyrics, a["pos"].as_f64().unwrap(), a["threshold"].as_f64().unwrap()))
        }
        "lyrics_active" => {
            let folder = scratch("lyrics");
            let path = folder.join("state.json");
            let config = config_with(&json!({"lyrics": {"pause_hold": a["pause_hold"]}}));
            let mut lyrics = Lyrics::new(path.clone());
            let steps = a["steps"].as_array().unwrap();
            let results: Vec<bool> = steps
                .iter()
                .map(|step| {
                    write_state(&path, &step[1], step[2].as_f64().unwrap());
                    lyrics.active(step[0].as_f64().unwrap(), &config)
                })
                .collect();
            json!(results)
        }
        "video" => video(a),
        other => panic!("no such call {other}"),
    })
}

/// A 1-bit picture's rows packed MSB first, as Pillow's tobytes() gives them.
fn bits(c: &Canvas) -> Vec<u8> {
    let stride = c.width.div_ceil(8);
    let mut out = vec![0; stride * c.height];
    for y in 0..c.height {
        for x in 0..c.width {
            if c.get(x, y) {
                out[y * stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    out
}

/// An empty folder of its own for a test.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("apex-oledd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn lyrics(a: &Value, fonts: &Fonts<'_, '_>) -> Result<Value, FontError> {
    let folder = scratch("lyrics");
    let path = folder.join("state.json");
    write_state(&path, &a["state"], 1e9);
    let config = config_with(&a["config"]);
    let mut lyrics = Lyrics::new(path);
    let active = lyrics.active(1000.0, &config);
    let drawn = lyrics.render(1000.0, &config, fonts)?;
    Ok(json!({"active": active, "frame": drawn.map(|c| frame(&c))}))
}

fn video(a: &Value) -> Value {
    let folder = scratch("video");
    let recorded: Vec<_> = [("a.fb", 10, 40), ("b.fb", 3, 60)]
        .into_iter()
        .flat_map(|(name, count, seed)| {
            let made = frames(count, seed);
            std::fs::write(folder.join(name), made.concat()).unwrap();
            made
        })
        .collect();
    std::fs::write(folder.join("empty.fb"), b"").unwrap();
    let shown = folder.to_string_lossy();
    let tracks: serde_json::Map<String, Value> = a["tracks"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), json!(v.as_str().unwrap().replace("$DIR", &shown))))
        .collect();
    let mut changes = json!({"video": {"tracks": tracks}});
    for (key, value) in a["video"].as_object().into_iter().flatten() {
        changes["video"][key] = value.clone();
    }
    let config = config_with(&changes);
    let path = folder.join("state.json");
    write_state(&path, &a["state"], 1e9);
    let mut video = Video::new(path);
    let now = a["now"].as_f64().unwrap();
    let active = video.active(now, &config);
    let fb = if active { video.render(now, &config) } else { None };
    json!({"active": active, "frame": fb.map(|fb| recorded.iter().position(|f| *f == fb).unwrap())})
}

/// A made-up computer: files by path, what each command prints (None: it can't run), and two clocks.
#[derive(Default)]
struct TestHost {
    files: RefCell<BTreeMap<String, String>>,
    commands: RefCell<Vec<(Vec<String>, Option<String>)>>,
    /// What each URL answers (None: nothing does).
    pages: RefCell<BTreeMap<String, Option<String>>>,
    now: Cell<f64>,
    monotonic: Cell<f64>,
    /// Every file read, in order.
    reads: RefCell<Vec<String>>,
}

impl TestHost {
    /// The loop's clocks: wall time, and the monotonic one 900 s behind it.
    fn set_clock(&self, now: f64) {
        self.now.set(now);
        self.monotonic.set(now - 900.0);
    }
}

impl Host for TestHost {
    fn read(&self, path: &str) -> Option<String> {
        self.reads.borrow_mut().push(path.to_owned());
        self.files.borrow().get(path).cloned()
    }
    fn readable(&self, path: &str) -> bool {
        self.files.borrow().contains_key(path)
    }
    fn children(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{dir}/");
        let mut names: Vec<String> = self
            .files
            .borrow()
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix).map(|rest| rest.split('/').next().unwrap().to_owned()))
            .collect();
        names.dedup();
        names
    }
    fn get(&self, url: &str) -> Option<String> {
        self.pages.borrow().get(url).cloned().flatten()
    }
    fn run(&self, argv: &[&str], _: f64) -> Option<String> {
        let commands = self.commands.borrow();
        let found = commands.iter().rev().find(|(want, _)| want.iter().map(String::as_str).eq(argv.iter().copied()));
        found.map_or_else(|| Some(String::new()), |(_, out)| out.clone())
    }
    fn now(&self) -> f64 {
        self.now.get()
    }
    fn monotonic(&self) -> f64 {
        self.monotonic.get()
    }
    fn uid(&self) -> u32 {
        1000
    }
    fn home_disk(&self) -> Option<(u64, u64)> {
        Some((250, 1000))
    }
}

fn place(host: &TestHost, changes: &Value) {
    for (path, text) in changes.as_object().unwrap() {
        match text.as_str() {
            Some(text) => host.files.borrow_mut().insert(path.clone(), text.to_owned()),
            None => host.files.borrow_mut().remove(path),
        };
    }
}

fn pair(p: Option<(f64, f64)>) -> Value {
    json!(p.map(|(a, b)| json!([a, b])))
}

/// The recorded run of the sensors, step by step, with idle frames drawn along the way.
fn sensors(args: &Value, fonts: &Fonts<'_, '_>) -> Result<Value, FontError> {
    let host = TestHost::default();
    place(&host, &args["base"]);
    let mut config = config::defaults();
    for (section, values) in args["idle"].as_object().into_iter().flatten() {
        for (key, value) in values.as_object().unwrap() {
            let value = steelmc_common::Json::parse(&value.to_string()).unwrap();
            if let steelmc_common::Json::Obj(pairs) = &mut config {
                pairs.iter_mut().find(|(k, _)| k == section).unwrap().1.insert(key, value);
            }
        }
    }
    let logs = scratch("game-logs");
    config.insert("game", {
        let mut game = config.get("game").cloned().unwrap();
        game.insert("mangohud_logs", logs.to_string_lossy().into_owned().into());
        game
    });
    let mut results = Vec::new();
    let slow = std::sync::Mutex::new(Slow::default());
    let mut sensors: Option<Sensors<'_>> = None;
    let mut game: Option<Game> = None;
    for step in args["steps"].as_array().unwrap() {
        place(&host, &step["files"]);
        write_logs(&logs, &step["logs"]);
        for c in step["commands"].as_array().unwrap() {
            let words = c[0].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_owned()).collect();
            host.commands.borrow_mut().push((words, c[1].as_str().map(str::to_owned)));
        }
        host.now.set(step["time"].as_f64().unwrap());
        host.monotonic.set(step["monotonic"].as_f64().unwrap());
        let call = step["call"].as_str().unwrap();
        if call == "new" {
            sensors = Some(Sensors::new(&host, &slow));
            results.push(Value::Null);
            continue;
        }
        if call == "game_new" {
            game = Some(Game::new(MangoHud::new(logs.clone())));
            results.push(Value::Null);
            continue;
        }
        let s = sensors.as_mut().expect("made first");
        results.push(match call {
            "game_active" => json!(game.as_mut().unwrap().active(host.now.get(), &config, s)),
            "render_game" => frame(&game.as_mut().unwrap().render(host.now.get(), &config, fonts, s)?),
            "cpu_util" => json!(s.cpu_util()),
            "cpu_watts" => json!(s.cpu_watts()),
            "cpu_temp" => json!(s.cpu_temp()),
            "mem" => pair(s.mem()),
            "swap" => pair(s.swap()),
            "swap_rate" => pair(s.swap_rate()),
            "gpu_awake" => json!(Slow::gpu_awake(&host)),
            "poll_gpu" => {
                slow.lock().unwrap().poll_gpu(&host);
                s.gpu().map_or_else(|| json!({}), |g| {
                    json!({"temp": g.temp, "watts": g.watts, "util": g.util, "vram_used": g.vram_used, "vram_total": g.vram_total})
                })
            }
            "poll_session" => {
                slow.lock().unwrap().poll_session(&host);
                s.session().map_or_else(|| json!({}), |x| json!({"locked": x.locked, "idle": x.idle}))
            }
            "poll_gamemode" => {
                slow.lock().unwrap().poll_gamemode(&host);
                json!(slow.lock().unwrap().gamemode())
            }
            "render_idle" => frame(&idle::render(s, &config, fonts)?),
            other => panic!("no such step {other}"),
        });
    }
    Ok(Value::Array(results))
}

#[test]
fn every_recorded_call_matches_the_python_daemon() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/daemon.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json");
    assert!(cases.len() >= 600, "only {} cases", cases.len());
    let Ok(text) = Text::load() else {
        eprintln!("FreeType or raqm isn't installed: the daemon's cases are skipped");
        return;
    };
    let fontconfig = fontconfig();
    let fallbacks = ["Noto Sans CJK JP".to_owned(), "Noto Emoji".to_owned()];
    let fonts = Fonts::new(&text, &[fonts_dir()], "condensed", &fallbacks, &*fontconfig).expect("the test fonts");
    let no_jpeg = matches!(decode_jpeg(&[]), Err(JpegError::NoLibrary));
    if no_jpeg {
        eprintln!("libturbojpeg isn't installed: the JPEG covers are skipped");
    }
    let failures: Vec<String> = cases
        .iter()
        .filter(|case| {
            let picture = case["args"]["picture"].as_str().map(Path::new);
            !(no_jpeg && picture.is_some_and(|p| p.extension().is_some_and(|e| e == "jpg")))
        })
        .filter_map(|case| {
            let call = case["call"].as_str().unwrap();
            let got = run(call, &case["args"], &fonts).unwrap_or_else(|e| json!(format!("error: {e}")));
            let recorded = if call == "qwen" { floats(&case["result"]) } else { case["result"].clone() };
            let got = if call == "qwen" { floats(&got) } else { got };
            (got != recorded).then(|| format!("{call} {}: got {got}, recorded {recorded}", case["args"]))
        })
        .collect();
    assert!(failures.is_empty(), "{} of {} calls differ:\n\n{}", failures.len(), cases.len(), failures.join("\n"));
}

/// The recorded panel: every report it took, when, or "no such device" while it's unplugged.
struct LoopPanel {
    sent: Rc<RefCell<Vec<Value>>>,
    now: Rc<Cell<f64>>,
    plugged: Rc<Cell<bool>>,
}

impl steelmc_hid::Transport for LoopPanel {
    fn write(&mut self, _: &[u8]) -> std::io::Result<()> {
        unreachable!("the panel takes feature reports")
    }
    fn read(&mut self, _: usize, _: std::time::Duration) -> std::io::Result<Option<Vec<u8>>> {
        unreachable!("the panel is never read")
    }
    fn set_feature(&mut self, report: &[u8]) -> std::io::Result<()> {
        if !self.plugged.get() {
            return Err(std::io::Error::from_raw_os_error(19));
        }
        self.sent.borrow_mut().push(json!([self.now.get(), hex(&report[2..642])]));
        Ok(())
    }
    fn get_feature(&mut self, _: u8, _: usize) -> std::io::Result<Vec<u8>> {
        unreachable!("the panel is never read")
    }
}

/// logind's answer about the session, and the slow reads taken again.
fn set_session(host: &TestHost, slow: &std::sync::Mutex<Slow>, locked: &Value, idle: &Value) {
    let argv = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    let hints = format!("LockedHint={}\nIdleHint={}\n", locked.as_str().unwrap(), idle.as_str().unwrap());
    host.commands.borrow_mut().extend([
        (argv(&["loginctl", "show-user", "1000", "-p", "Display", "--value"]), Some("2\n".to_owned())),
        (argv(&["loginctl", "show-session", "2", "-p", "LockedHint", "-p", "IdleHint"]), Some(hints)),
    ]);
    slow.lock().unwrap().poll_session(host);
}

/// An event from outside the daemon: the session, gamemode, a MangoHud log or the music player's state.
fn outside(event: &Value, host: &TestHost, slow: &std::sync::Mutex<Slow>, folder: &Path) {
    let now = host.now();
    match event[1].as_str().unwrap() {
        "session" => set_session(host, slow, &event[2], &event[3]),
        "nowplaying" => write_state(&folder.join("state.json"), &event[2], now),
        "gamemode" => {
            let words = ["gamemoded", "-s"].map(str::to_owned).to_vec();
            let out = if event[2].as_bool().unwrap() { "active" } else { "inactive" };
            host.commands.borrow_mut().push((words, Some(format!("gamemode is {out}\n"))));
            slow.lock().unwrap().poll_gamemode(host);
        }
        "mangohud" => write_logs(&folder.join("mangohud"), &json!({event[2].as_str().unwrap(): [event[3], now]})),
        other => panic!("no such event {other}"),
    }
}

/// The loop's folder: a made-up hidraw tree with the panel, the config ($DIR in it being the folder), and a.fb, 10
/// frames of video.
fn loop_folder(config: &str) -> (PathBuf, PathBuf) {
    let folder = scratch("loop");
    let hidraw = folder.join("hidraw");
    std::fs::create_dir_all(hidraw.join("hidraw2/device")).unwrap();
    std::fs::write(hidraw.join("hidraw2/device/uevent"), "HID_ID=0003:00001038:00001640\n").unwrap();
    std::fs::write(
        hidraw.join("hidraw2/device/report_descriptor"),
        [0x06, 0xC0, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x09, 0xF2, 0x96, 0x82, 0x02, 0xB1, 0x02, 0xC0],
    )
    .unwrap();
    std::fs::write(folder.join("config.toml"), config.replace("$DIR", &folder.to_string_lossy())).unwrap();
    std::fs::write(folder.join("a.fb"), frames(10, 40).concat()).unwrap();
    (folder, hidraw)
}

/// apex-oledd's loop over the recorded timeline: socket commands, unplugging, the session, gamemode, MangoHud logs
/// and the music player's state at their times, the clock moved only by the loop's waits.
fn run_loop(args: &Value, fonts: &Fonts<'_, '_>) -> Result<Value, FontError> {
    use apex_oled::daemon::run::{Absence, Daemon, Panel, Views, Wait, actives, sources};
    use apex_oled::daemon::state::{Afk, State, Tools, handle};
    let (folder, hidraw) = loop_folder(args["config"].as_str().unwrap());
    let nowplaying = folder.join("state.json");
    let mut views = Views::new(&nowplaying, &folder.join("mangohud"));
    let config = config::load(&folder.join("config.toml"));
    let host = TestHost::default();
    place(&host, &args["base"]);
    host.set_clock(1000.0);
    let started = apex_oled::daemon::input::start(&config, &host);
    let seen = started.presence.as_ref().map(|p| (p.timeout, p.seen()));
    let afk = |host: &TestHost| {
        seen.map(|(after, s)| Afk { idle_for: host.monotonic() - s.last_input, after, watching: s.watching })
    };
    let slow = std::sync::Mutex::new(Slow::default());
    let mut sensors = Sensors::new(&host, &slow);
    let kinds = sources(&config, args["only"].as_str()).expect("sources");
    let mut state = State { sources: kinds.iter().map(|k| k.name().to_owned()).collect(), ..State::default() };
    let (sent, clock, plugged) =
        (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(1000.0)), Rc::new(Cell::new(true)));
    let mut open = {
        let (sent, clock, plugged) = (sent.clone(), clock.clone(), plugged.clone());
        move |_: &Path| Ok(LoopPanel { sent: sent.clone(), now: clock.clone(), plugged: plugged.clone() })
    };
    let mut events: std::collections::VecDeque<Value> = args["events"].as_array().unwrap().iter().cloned().collect();
    events.push_back(json!([args["end"], "stop"]));
    let (mut lines, mut replies, mut stopped) = (started.lines, Vec::new(), false);
    let mut panel = Panel::default();
    let tools = Tools { fonts, config: &config };
    loop {
        if stopped {
            break;
        }
        let now = clock.get();
        host.set_clock(now);
        let session = slow.lock().unwrap().session().unwrap_or_default();
        let away = afk(&host).is_some_and(|a| a.watching > 0 && a.idle_for >= a.after);
        let absence = Absence { locked: session.locked, idle: session.idle, away };
        let root = if plugged.get() { hidraw.clone() } else { folder.join("unplugged") };
        let mut daemon = Daemon {
            state: &mut state,
            config: &config,
            fonts,
            sensors: &mut sensors,
            sources: &kinds,
            views: &mut views,
            absence,
        };
        let wait = daemon.step(&mut panel, now, &mut open, None, &root, &mut lines);
        let (until, woken) = match wait {
            Wait::Ticks(t) => (now + t, false),
            Wait::Woken(t) => (now + t, true),
        };
        // the wait, firing the events it passes, and ending early on a stop (or, blanked, a wake)
        let already = if woken { state.wake } else { stopped };
        if !already {
            while events.front().is_some_and(|e| e[0].as_f64().unwrap() <= until) {
                let event = events.pop_front().unwrap();
                clock.set(clock.get().max(event[0].as_f64().unwrap()));
                host.set_clock(clock.get());
                match event[1].as_str().unwrap() {
                    "stop" => (stopped, state.wake) = (true, true),
                    "cmd" => {
                        let names = |s: &mut State, at: f64| actives(&kinds, s, &mut views, &sensors, &config, at);
                        let message = steelmc_common::Json::parse(&event[2].to_string()).unwrap();
                        let (reply, line) =
                            handle(&mut state, &message, &tools, clock.get(), afk(&host), &mut { names })?;
                        lines.extend(line);
                        replies.push(json!([clock.get(), serde_json::from_str::<Value>(&reply.dumps()).unwrap()]));
                    }
                    "plug" => plugged.set(event[2].as_bool().unwrap()),
                    _ => outside(&event, &host, &slow, &folder),
                }
                if (woken && state.wake) || (!woken && stopped) {
                    break;
                }
            }
            if !(woken && state.wake || !woken && stopped) {
                clock.set(clock.get().max(until));
            }
        }
        if woken {
            state.wake = false;
        }
    }
    Daemon::finish(&mut panel);
    let _ = std::fs::remove_dir_all(&folder);
    let log: String = lines.iter().fold(String::new(), |mut log, line| {
        log.push_str(line);
        log.push('\n');
        log
    });
    Ok(json!({"log": log, "sent": *sent.borrow(), "replies": replies}))
}

const AMD: &str = "/sys/bus/pci/devices/0000:03:00.0";

/// A made-up AMD card with amdgpu's files: 37% busy, 2 of 8 GiB of VRAM, 54 °C, 120.5 W; and its power state, if
/// it has one.
fn amd_card(status: Option<&str>) -> TestHost {
    let host = TestHost::default();
    let mut files = vec![
        ("class", "0x030000\n"),
        ("vendor", "0x1002\n"),
        ("gpu_busy_percent", "37\n"),
        ("mem_info_vram_used", "2147483648\n"),
        ("mem_info_vram_total", "8589934592\n"),
        ("hwmon/hwmon4/temp1_input", "54000\n"),
        ("hwmon/hwmon4/power1_average", "120500000\n"),
    ];
    files.extend(status.map(|s| ("power/runtime_status", s)));
    for (name, text) in files {
        host.files.borrow_mut().insert(format!("{AMD}/{name}"), text.to_owned());
    }
    host
}

const AMD_READING: Gpu = Gpu { temp: 54, watts: 120.5, util: 37, vram_used: 2.0, vram_total: 8.0 };

fn polled(host: &TestHost, slow: &mut Slow) -> Option<Gpu> {
    slow.poll_gpu(host);
    slow.gpu()
}

#[test]
fn an_awake_amd_card_is_read_from_amdgpus_files() {
    assert_eq!(polled(&amd_card(Some("active")), &mut Slow::default()), Some(AMD_READING));
}

#[test]
fn an_amd_gpu_without_power_management_is_read() {
    assert_eq!(polled(&amd_card(None), &mut Slow::default()), Some(AMD_READING));
}

#[test]
fn a_suspended_amd_card_is_left_asleep() {
    let host = amd_card(Some("suspended"));
    assert_eq!(polled(&host, &mut Slow::default()), None);
    let figures: Vec<String> = host
        .reads
        .borrow()
        .iter()
        .filter(|p| p.contains("gpu_busy") || p.contains("mem_info") || p.contains("hwmon"))
        .cloned()
        .collect();
    assert!(figures.is_empty(), "reading these would wake it: {figures:?}");
}

#[test]
fn an_amd_card_missing_a_figure_gives_no_reading() {
    let host = amd_card(Some("active"));
    host.files.borrow_mut().remove(&format!("{AMD}/hwmon/hwmon4/temp1_input"));
    assert_eq!(polled(&host, &mut Slow::default()), None);
}

#[test]
fn an_idle_amd_card_is_read_once_a_minute() {
    let host = amd_card(Some("active"));
    host.files.borrow_mut().insert(format!("{AMD}/gpu_busy_percent"), "0\n".to_owned());
    let mut slow = Slow::default();
    host.monotonic.set(100.0);
    assert_eq!(polled(&host, &mut slow).map(|g| g.util), Some(0));
    host.files.borrow_mut().insert(format!("{AMD}/gpu_busy_percent"), "50\n".to_owned());
    host.monotonic.set(130.0);
    assert_eq!(polled(&host, &mut slow).map(|g| g.util), Some(0), "not asked again within the minute");
    host.monotonic.set(161.0);
    assert_eq!(polled(&host, &mut slow).map(|g| g.util), Some(50));
}

#[test]
fn an_awake_nvidia_card_comes_before_an_amd_one() {
    let host = amd_card(Some("active"));
    let nvidia = "/sys/bus/pci/devices/0000:01:00.0";
    for (name, text) in [("class", "0x030000"), ("vendor", "0x10de"), ("power/runtime_status", "active")] {
        host.files.borrow_mut().insert(format!("{nvidia}/{name}"), text.to_owned());
    }
    let query = "--query-gpu=temperature.gpu,power.draw,utilization.gpu,memory.used,memory.total";
    let argv = ["nvidia-smi", query, "--format=csv,noheader,nounits"].map(str::to_owned).to_vec();
    host.commands.borrow_mut().push((argv, Some("62, 80.5, 97, 6144, 8192\n".to_owned())));
    let want = Gpu { temp: 62, watts: 80.5, util: 97, vram_used: 6.0, vram_total: 8.0 };
    assert_eq!(polled(&host, &mut Slow::default()), Some(want));
}
