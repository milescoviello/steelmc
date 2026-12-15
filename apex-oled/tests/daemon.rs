//! Every call recorded from apex-oledd's building blocks (record_daemon_fixtures.py) must return the same here.

use apex_oled::daemon::config;
use apex_oled::daemon::draw::{compose, draw_bar, otsu_threshold, tile_score};
use apex_oled::daemon::idle;
use apex_oled::daemon::layout::{
    Align, Fonts, break_units, draw_centered, draw_right, fit, layout_text, line_height, render_lines, row_steps,
    text_width, wrap,
};
use apex_oled::daemon::sensors::{Host, Sensors};
use apex_oled::panel::{HEIGHT, WIDTH, pack};
use apex_oled::text::{Canvas, FontChain, FontConfig};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use steelmc_hid::freetype::{FontError, Text};
use steelmc_hid::{hex, unhex};

fn fonts_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts")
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

/// The noise pictures record_daemon_fixtures.py draws on, from Python's random with the same seed.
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
        "sensors" => sensors(a, fonts)?,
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

/// A made-up computer: files by path, what each command prints (None: it can't run), and two clocks.
#[derive(Default)]
struct TestHost {
    files: RefCell<BTreeMap<String, String>>,
    commands: RefCell<Vec<(Vec<String>, Option<String>)>>,
    now: Cell<f64>,
    monotonic: Cell<f64>,
}

impl Host for TestHost {
    fn read(&self, path: &str) -> Option<String> {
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
    fn run(&self, argv: &[&str]) -> Option<String> {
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
    let mut results = Vec::new();
    let mut sensors: Option<Sensors<'_>> = None;
    for step in args["steps"].as_array().unwrap() {
        place(&host, &step["files"]);
        for c in step["commands"].as_array().unwrap() {
            let words = c[0].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_owned()).collect();
            host.commands.borrow_mut().push((words, c[1].as_str().map(str::to_owned)));
        }
        host.now.set(step["time"].as_f64().unwrap());
        host.monotonic.set(step["monotonic"].as_f64().unwrap());
        let call = step["call"].as_str().unwrap();
        if call == "new" {
            sensors = Some(Sensors::new(&host));
            results.push(Value::Null);
            continue;
        }
        let s = sensors.as_mut().expect("made first");
        results.push(match call {
            "cpu_util" => json!(s.cpu_util()),
            "cpu_watts" => json!(s.cpu_watts()),
            "cpu_temp" => json!(s.cpu_temp()),
            "mem" => pair(s.mem()),
            "swap" => pair(s.swap()),
            "swap_rate" => pair(s.swap_rate()),
            "gpu_awake" => json!(s.gpu_awake()),
            "poll_gpu" => {
                s.poll_gpu();
                s.gpu().map_or_else(|| json!({}), |g| {
                    json!({"temp": g.temp, "watts": g.watts, "util": g.util, "vram_used": g.vram_used, "vram_total": g.vram_total})
                })
            }
            "poll_session" => {
                s.poll_session();
                s.session().map_or_else(|| json!({}), |x| json!({"locked": x.locked, "idle": x.idle}))
            }
            "poll_gamemode" => {
                s.poll_gamemode();
                json!(s.gamemode())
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
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let call = case["call"].as_str().unwrap();
            let got = run(call, &case["args"], &fonts).unwrap_or_else(|e| json!(format!("error: {e}")));
            (got != case["result"]).then(|| format!("{call} {}: got {got}, recorded {}", case["args"], case["result"]))
        })
        .collect();
    assert!(failures.is_empty(), "{} of {} calls differ:\n\n{}", failures.len(), cases.len(), failures.join("\n"));
}
