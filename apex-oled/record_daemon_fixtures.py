#!/usr/bin/env python3
"""Record what apex-oledd's building blocks return for the inputs below into tests/daemon.json, for the Rust daemon to
match (see record_fixtures.py for the command line's). Text uses the fonts in tests/fonts and fontconfig's recorded
answers about them, so recordings are the same on any machine. Run it after changing apex-oledd; CI checks the file
is current."""
import base64
import contextlib
import io
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import types
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from unittest import mock

HERE = os.path.dirname(os.path.realpath(__file__))
_loader = SourceFileLoader("apex_oledd", os.path.join(HERE, "apex-oledd"))
oledd = module_from_spec(spec_from_loader(_loader.name, _loader))
sys.modules[_loader.name] = oledd
_loader.exec_module(oledd)
apex = oledd.apex
from PIL import Image  # noqa: E402

FONTS = os.path.join(HERE, "tests", "fonts")
PICTURES = os.path.join(HERE, "tests", "pictures")
with open(os.path.join(FONTS, "fontconfig.json")) as _f:
    FONTCONFIG = {tuple(a.replace("$FONTS", FONTS) for a in argv): out.replace("$FONTS", FONTS)
                  for argv, out in json.load(_f)}
real_run = subprocess.run


def fontconfig(argv, *rest, **kwargs):
    if argv[0] in ("fc-query", "fc-match"):
        return subprocess.CompletedProcess(argv, 0, stdout=FONTCONFIG.get(tuple(argv), ""), stderr="")
    return real_run(argv, *rest, **kwargs)


def frame(img):
    return apex.pack(img).hex()


def bitmap(hexed, size):
    """A 1-bit picture from its packed rows, as the fixtures keep tiles."""
    return Image.frombytes("1", size, bytes.fromhex(hexed))


def noise(seed, size=(128, 40)):
    rng = random.Random(seed)
    return Image.frombytes("1", size, bytes(rng.randrange(256) for _ in range((size[0] + 7) // 8 * size[1])))


TEXTS = [
    "Hello", "Blow by blow and go away", "The quick brown fox jumps over the lazy dog again",
    "君の名前を呼んだ、あの日の空は青かった。", "「ありがとう」ーー", "我们一起走过的路！", "ฉันรักเธอมากที่สุดในโลก",
    "Song 歌曲名 Title", "naïve café", "café", "שלום עולם", "한국어 노래 제목", "Supercalifragilisticexpialidocious",
    "a b c d e f g h", "  spaced   out  ", "",
]
CONFIGS = {
    "missing": None,
    "empty": "",
    "broken": "[display\nblank_on_lock = ",
    "merged": "[display]\nafk_minutes = 2\nburnin_shift = 0\n\n[video.tracks]\n\"Song A\" = \"/tmp/a.fb\"\n"
              "\"Song B\" = \"/tmp/b.fb\"\n\n[extra]\nnew = [1, 2.5, \"x\"]\n",
    "scalar-section": "title = \"ignored\"\n[fonts]\nui_size = 11\nfallback = []\n",
}


def cases():
    cfg = oledd.load_config("/nonexistent")
    fonts = oledd.Fonts(cfg)
    out = []

    def add(call, args, result):
        out.append({"call": call, "args": args, "result": result})

    for s in TEXTS:
        add("break_units", {"s": s}, [list(u) for u in oledd.break_units(s)])
        for size in (9, 10, 12):
            font = fonts.get(size)
            add("text_width", {"s": s, "size": size}, oledd.text_width(s, font))
            for avail, lines in ((60, 1), (60, 2), (120, 2), (60, 3), (40, 3)):
                add("wrap", {"s": s, "avail": avail, "size": size, "lines": lines}, oledd.wrap(s, avail, font, lines))
            for avail in (20, 50, 118):
                add("fit", {"s": s, "avail": avail, "size": size}, oledd.fit(s, avail, font))
        for w, h, sizes, max_lines in ((118, 36, [16, 14, 12, 10], 3), (80, 20, [12, 10], 2), (40, 12, [9], 3)):
            found = oledd.layout_text(s, w, h, fonts, sizes, max_lines)
            result = None if found is None else [found[0], next(z for z in sizes if fonts.get(z) is found[1]), found[2]]
            add("layout_text", {"s": s, "width": w, "height": h, "sizes": sizes, "max_lines": max_lines}, result)
    for size in (8, 9, 10, 12, 16, 30):
        font = fonts.get(size)
        add("line_height", {"size": size}, oledd.line_height(font))
        for count, height in ((3, 40), (2, 40), (1, 40), (4, 20), (3, 5)):
            add("row_steps", {"size": size, "count": count, "height": height}, oledd.row_steps(font, count, height))
    for lines in ([], ["One"], ["PANEL ON"], ["Two", "lines"], ["a", "b", "c", "d", "e"], ["日本語", "שלום"]):
        for align in ("left", "center", "right"):
            for size in (10, 12):
                ctx = oledd.Context.__new__(oledd.Context)
                ctx.cfg, ctx.fonts = cfg, fonts
                add("render_lines", {"lines": lines, "align": align, "size": size},
                    frame(ctx.render_lines(lines, align=align, size=size)))
    for s, y, x0, x1 in (("Centred", 5, 0, 128), ("Wide text that overflows", 20, 10, 60), ("日本", 0, 64, 128)):
        img = Image.new("1", (128, 40), 0)
        oledd.draw_centered(img, y, s, fonts.get(10), x0, x1)
        add("draw_centered", {"s": s, "y": y, "x0": x0, "x1": x1, "size": 10}, frame(img))
    for s, right, y in (("42%", 125, 3), ("1234 MB", 60, 14), ("x", 0, 30)):
        img = Image.new("1", (128, 40), 0)
        oledd.draw_right(img, right, y, s, fonts.get(9))
        add("draw_right", {"s": s, "right": right, "y": y, "size": 9}, frame(img))
    for i, (box, frac) in enumerate([((0, 0, 60, 6), 0.5), ((10, 10, 120, 16), None), ((5, 30, 7, 35), 0.9),
                                     ((0, 0, 127, 39), 1.4), ((3, 3, 40, 8), -1.0), ((3, 3, 40, 8), 0.004),
                                     ((100, 35, 140, 45), 0.75), ((20, 20, 21, 30), 1.0)]):
        img = noise(i) if i % 2 else Image.new("1", (128, 40), 0)
        oledd.draw_bar(img, box, frac)
        add("draw_bar", {"box": list(box), "frac": frac, "noise": i if i % 2 else None}, frame(img))
    for now in (0.0, 1.0, 152.75, 305.5, 458.0, 610.9, 1234567.0, -3.0):
        for radius, period in ((2, 611.0), (3, 60.0), (0, 611.0)):
            cfg2 = {"display": {"burnin_shift": radius, "burnin_period": period}}
            add("compose", {"now": now, "radius": radius, "period": period},
                frame(oledd.compose(noise(7), now, cfg2)))
    rng = random.Random(3)
    for i in range(6):
        hist = [rng.randrange(0, 50) if rng.random() < 0.6 else 0 for _ in range(256)]
        add("otsu_threshold", {"histogram": hist}, oledd.otsu_threshold(hist))
    add("otsu_threshold", {"histogram": [0] * 256}, oledd.otsu_threshold([0] * 256))
    add("otsu_threshold", {"histogram": [0] * 100 + [7] + [0] * 155}, oledd.otsu_threshold([0] * 100 + [7] + [0] * 155))
    for seed, size in ((1, (34, 34)), (2, (8, 5)), (3, (1, 1))):
        tile = noise(seed, size)
        add("tile_score", {"tile": tile.tobytes().hex(), "width": size[0], "height": size[1]}, oledd.tile_score(tile))
    for name in ("blank", "lit"):
        tile = Image.new("1", (10, 10), 1 if name == "lit" else 0)
        add("tile_score", {"tile": tile.tobytes().hex(), "width": 10, "height": 10}, oledd.tile_score(tile))
    out += art_cases()
    out += lyrics_cases(cfg, fonts)
    out += video_cases(cfg)
    out.append(mangohud_case())
    out += [qwen_case(fonts, *case) for case in QWEN_CASES]
    out += input_cases()
    for n in (0, 999, 999.5, 1000, 1499, 1500, 2500, 201234, 999999, 1000000, 1449999, 1450000, 23456789):
        out.append({"call": "si_k", "args": {"n": n}, "result": oledd.si_k(n)})
    for secs in (-5, 0, 42.9, 59, 60, 185, 599, 600, 3599, 3600, 3725.5, 90061):
        out.append({"call": "short_secs", "args": {"secs": secs}, "result": oledd.short_secs(secs)})
    for name, text in CONFIGS.items():
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "config.toml")
            if text is not None:
                with open(path, "w") as f:
                    f.write(text)
            add("load_config", {"name": name, "toml": text}, oledd.load_config(path))
    return out


def grey(seed, size, low=0, high=255):
    rng = random.Random(seed)
    return Image.frombytes("L", size, bytes(rng.randint(low, high) for _ in range(size[0] * size[1])))


def art_cases():
    """Pillow's steps for cover art, then whole tiles from every test picture."""
    from PIL import ImageFilter, ImageOps
    out = []
    greys = [grey(1, (34, 34)), grey(2, (1, 1)), grey(3, (2, 5)), grey(4, (7, 3)), grey(5, (60, 20), 90, 140),
             grey(6, (34, 34), 200, 210), Image.new("L", (5, 5), 77), grey(7, (16, 16), 0, 3)]
    for g in greys:
        args = {"grey": g.tobytes().hex(), "width": g.width, "height": g.height}
        out.append({"call": "unsharp_mask", "args": args,
                    "result": g.filter(ImageFilter.UnsharpMask(radius=1, percent=150, threshold=0)).tobytes().hex()})
        out.append({"call": "autocontrast", "args": args, "result": ImageOps.autocontrast(g).tobytes().hex()})
        out.append({"call": "equalize", "args": args, "result": ImageOps.equalize(g).tobytes().hex()})
    source = oledd.LyricsSource.__new__(oledd.LyricsSource)
    for picture in sorted(os.listdir(PICTURES)):
        for side, mode in [(34, m) for m in ("auto", "otsu", "threshold", "dither", "equalize")] + [(16, "auto"),
                                                                                                    (1, "auto")]:
            source._art = {}
            tile = source._thumb(os.path.join(PICTURES, picture), (side, side), mode)
            out.append({"call": "thumbnail", "args": {"picture": picture, "side": side, "mode": mode},
                        "result": None if tile is None else tile.tobytes().hex()})
    return out


SONG = [[0.5, ""], [10.0, "First line here"], [14.0, "君の名前を呼んだ"],
        [18.0, "A much longer lyric line that needs to wrap over a few rows to fit"], [22.0, ""],
        [40.0, "After the break"],
        [44.0, "Supercalifragilisticexpialidocious and then some more words to overflow everything entirely past "
               "three rows of text, and a few more after that to be sure"], [60.0, "שלום עולם"]]
PLAYING = {"title": "Song Title", "artist": "Artist", "playing": True, "anchor_wall": 1000.0, "anchor_pos": 11.0,
           "written_at": 999.0, "duration": 200.0, "lyrics": SONG, "lyrics_synced": True,
           "cover_file": "$PICTURES/wide-rgb.png"}
LYRICS_STATES = [
    ("intro", {"anchor_pos": 5.0}, None),
    ("first-line", {}, None),
    ("japanese", {"anchor_pos": 15.0}, None),
    ("wraps", {"anchor_pos": 19.5}, None),
    ("blank-line", {"anchor_pos": 23.0}, None),
    ("break", {"anchor_pos": 31.0}, None),
    ("after-break", {"anchor_pos": 41.0}, None),
    ("overflows", {"anchor_pos": 45.0}, None),
    ("hebrew", {"anchor_pos": 61.0}, None),
    ("outro", {"anchor_pos": 75.0}, None),
    ("past-the-end", {"anchor_pos": 300.0}, None),
    ("moving-anchor", {"anchor_wall": 990.0, "anchor_pos": 1.0}, None),
    ("before-start", {"anchor_pos": -4.0, "anchor_wall": 1000.0}, None),
    ("paused", {"playing": False, "anchor_pos": 15.0}, None),
    ("not-synced", {"lyrics_synced": False}, None),
    ("no-lyrics", {"lyrics": []}, None),
    ("no-artist", {"artist": "", "anchor_pos": 5.0}, None),
    ("long-title", {"title": "A Title Long Enough That It Has To Wrap Onto Two Rows Or More", "anchor_pos": 5.0}, None),
    ("japanese-title", {"title": "夜に駆ける (Racing into the Night)", "artist": "YOASOBI", "anchor_pos": 5.0}, None),
    ("hebrew-title", {"title": "שיר ישן", "anchor_pos": 5.0}, None),
    ("long-pair", {"artist": "An Artist With A Long Name", "title": "And A Long Title Too"}, None),
    ("title-only", {"artist": "", "anchor_pos": 11.0}, None),
    ("no-title", {"title": "", "anchor_pos": 11.0}, None),
    ("no-art", {"anchor_pos": 5.0}, {"lyrics": {"album_art": False}}),
    ("small-art", {"anchor_pos": 5.0}, {"lyrics": {"art_size": 20, "art_mode": "otsu"}}),
    ("dithered-art", {"anchor_pos": 5.0, "cover_file": "$PICTURES/gradient-rgb.png"},
     {"lyrics": {"art_mode": "dither"}}),
    ("missing-cover", {"anchor_pos": 5.0, "cover_file": "/nonexistent/cover.jpg"}, None),
    ("not-a-picture", {"anchor_pos": 5.0, "cover_file": "$FONTS/fontconfig.json"}, None),
    ("no-duration", {"duration": 0}, None),
    ("short-gap", {"anchor_pos": 31.0}, {"lyrics": {"gap_seconds": 30}}),
    ("smaller-fonts", {"anchor_pos": 19.5}, {"fonts": {"lyric_size": 10, "small_size": 8}}),
    ("stale", {"written_at": 900.0}, None),
    ("empty", None, None),
]


def state_text(state):
    return json.dumps(state, ensure_ascii=False).replace("$PICTURES", PICTURES).replace("$FONTS", FONTS)


def lyrics_cases(cfg, fonts):
    out = []
    for name, changes, overrides in LYRICS_STATES:
        state = {} if changes is None else {**PLAYING, **changes}
        conf = {k: dict(v) for k, v in cfg.items()}
        for section, values in (overrides or {}).items():
            conf[section].update(values)
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "state.json")
            with open(path, "w") as f:
                f.write(state_text(state))
            source = oledd.LyricsSource(types.SimpleNamespace(cfg=conf, fonts=fonts), path)
            active = source.active(1000.0)
            img = source.render(1000.0)
        out.append({"call": "lyrics", "args": {"name": name, "state": state, "config": overrides},
                    "result": {"active": active, "frame": None if img is None else frame(img)}})
    for pos, threshold in ((0.0, 8.0), (5.0, 8.0), (11.0, 8.0), (21.9, 3.0), (30.0, 8.0), (30.0, 9.0), (39.0, 8.0),
                           (100.0, 8.0)):
        out.append({"call": "in_gap", "args": {"lyrics": SONG, "pos": pos, "threshold": threshold},
                    "result": oledd.LyricsSource.in_gap(SONG, pos, threshold)})
    # playing, paused (held, then handed back), resumed, stopped, gone, broken, back: (now, state or None, mtime)
    steps = [(1000.0, PLAYING, 1), (1000.1, {**PLAYING, "title": ""}, 2), (1000.5, {**PLAYING, "playing": False}, 3),
             (1003.0, {**PLAYING, "playing": False}, 4), (1006.0, {**PLAYING, "playing": False}, 5),
             (1007.0, PLAYING, 6), (1008.0, {**PLAYING, "playing": False}, 7), (1008.1, None, 8),
             (1009.0, None, 9), (1010.0, "{broken", 10), (1011.0, PLAYING, 11), (1011.1, PLAYING, 11),
             (1012.0, {**PLAYING, "written_at": 980.0}, 12), (1013.0, {**PLAYING, "title": "Other"}, 12)]
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, "state.json")
        conf = {k: dict(v) for k, v in cfg.items()}
        conf["lyrics"]["pause_hold"] = 4.0
        source = oledd.LyricsSource(types.SimpleNamespace(cfg=conf, fonts=fonts), path)
        results = []
        for now, state, mtime in steps:
            if state is None:
                if os.path.exists(path):
                    os.remove(path)
            else:
                with open(path, "w") as f:
                    f.write(state if isinstance(state, str) else state_text(state))
                os.utime(path, (1e9 + mtime, 1e9 + mtime))
            results.append(source.active(now))
    out.append({"call": "lyrics_active", "args": {"steps": [[n, s, 1e9 + m] for n, s, m in steps], "pause_hold": 4.0},
                "result": results})
    return out


HEADER = "os,cpu,gpu\nfps,frametime,cpu_load\n"
MANY = "".join(f"{60 + i % 7}.5,16.{i % 10},3{i % 9}\n" for i in range(100))
# (now, logs written: name -> [text, modified] or None to remove one)
MANGOHUD_STEPS = [
    (1000.0, {}),
    (1000.5, {"game.csv": [HEADER, 1000.0]}),
    (1002.0, {}),
    (1002.5, {"game.csv": [HEADER + "60.4,16.5,30\n", 1002.0]}),
    (1003.0, {"game.csv": [HEADER + "60.4,16.5,30\n61.2,16", 1003.0]}),
    (1004.0, {"game_summary.csv": ["fps\n1,2\n", 1004.0], "notes.txt": ["5\n", 1004.0],
              "old.csv": ["9\n", 1004.0 - 2 * 86400 - 10]}),
    (1006.5, {}),
    (1007.0, {"game2.csv": ["-1,0\n", 1007.0]}),
    (1008.5, {}),
    (1009.0, {"game2.csv": ["-1,0\n1_44.0,7\n", 1009.0]}),
    (1009.5, {"game2.csv": ["-1,0\nnan,1\n", 1009.5]}),
    (1010.0, {"game2.csv": ["-1,0\né9,1\n", 1010.0]}),
    (1010.5, {"game2.csv": ["-1,0\n 90 ,5\r\n", 1010.5]}),
    (1011.0, {"game2.csv": [HEADER + MANY + "77.5,1,1\n", 1011.0]}),
    (1011.5, {"game2.csv": None}),
    (1013.0, {}),
]


def write_logs(folder, logs):
    for name, entry in logs.items():
        path = os.path.join(folder, name)
        if entry is None:
            os.remove(path)
            continue
        with open(path, "w") as f:
            f.write(entry[0])
        os.utime(path, (entry[1], entry[1]))


def mangohud_case():
    """MangoHud's frame rate over a run of logs written, rescanned, cut off, gone stale and pruned."""
    with tempfile.TemporaryDirectory() as folder:
        mango = oledd.MangoHudFps({"game": {"mangohud_logs": folder}})
        results = []
        for now, logs in MANGOHUD_STEPS:
            write_logs(folder, logs)
            results.append([mango.read(now), sorted(os.listdir(folder))])
    return {"call": "mangohud", "args": {"steps": MANGOHUD_STEPS}, "result": results}


# (node, name, key, rel, props, a person's?): capability bitmaps as real devices print them
DEVICES = [
    ("event0", "Lid Switch", "0", "0", "0", False),
    ("event1", "Power Button", "8000 10000000000000 0", "0", "0", False),
    ("event3", "AT Translated Set 2 keyboard", "402000007 ff803078f800d001 feffffdfffcfffff fffffffffffffffe", "0", "0",
     True),
    ("event5", "GXTP5100:00 27C6:01E0 Touchpad", "e520 10000 0 0 0 0", "0", "5", True),
    ("event9", "Video Bus", "3e000b00000000 0 0 0", "0", "0", False),
    ("event17", "SteelSeries Aerox 9 Wireless", "ff0000 0 0 0 0", "1943", "0", True),
    ("event22", "sof-hda-dsp Headphone", "40 0 0 0 0 0 0 1000000000 c000000000000 0", "0", "0", False),
    ("event24", "SteelSeries Apex Pro Gen 3 Consumer Control", "1 0 0 0 0", "0", "0", False),
    ("event26", "SteelSeries Apex Pro Gen 3", "1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe", "0",
     "0", True),
    ("event257", "AirPods Max (AVRCP)",
     "2fc800 145200000000 0 10300 49e800000c00 e16800000000f f810000010000ffc", "0", "0", False),
    ("event40", "Xbox Wireless Controller", "7fdb000000000000 0 0 0 0", "0", "0", True),
    ("event41", "Controller Motion Sensors", "0", "0", "40", False),
    ("event42", "Pad With Sensors Built In", "7fdb000000000000 0 0 0 0", "0", "40", False),
    ("event12", "ydotoold virtual device", "ffffffffff 0 fffffffffffffffe", "147", "0", False),
    ("event30", "Mouse passthrough", "ff0000 0 0 0 0", "1943", "0", False),
    ("event43", "Sunshine X-Box One (virtual) pad", "7fdb000000000000 0 0 0 0", "0", "0", False),
    ("event50", "  Spaced  Name\t", "ffffffffff 0 0 0 0", "0", "0", True),
    ("event51", "Odd Bitmap", "zz 1", "0", "0x10", False),
]


def input_files(devices=DEVICES):
    """The made-up /sys/class/input the devices above make, as files."""
    files = {}
    for node, name, key, rel, props, _ in devices:
        base = f"/sys/class/input/{node}/device/"
        files.update({base + "name": name + "\n", base + "capabilities/key": key + "\n",
                      base + "capabilities/rel": rel + "\n", base + "properties": props + "\n"})
    return files


def event(etype, code, value):
    return oledd.Presence.EVENT.pack(0, 0, etype, code, value)


SYN = event(0, 0, 0)
HOTKEY_CONFIGS = [
    None,
    {"modifier": "LeftMeta", "bindings": {"o": "cycle", "F1": "mode:idle", "nonsense": "mode:idle", "9": "blank",
                                          "f12": "mode:game", "O": "blank", "f0": "x", "f+1": "x", "Space": "mode:"}},
    {"modifier": "hyper", "bindings": {"a": "cycle"}},
    {"bindings": {}},
    {"modifier": "rightalt", "bindings": {"q": 7}},
]
# what the keyboard sends: the modifier down, keys, autorepeat, the modifier up, other event types
HOTKEY_STREAM = b"".join([
    event(1, 24, 1), SYN, event(1, 126, 1), event(1, 24, 1), event(1, 24, 2), event(1, 24, 0), SYN,
    event(1, 23, 1), event(1, 38, 1), event(1, 59, 1), event(1, 125, 1), event(4, 4, 30), event(1, 24, 1),
    event(1, 10, 1), event(1, 88, 1), event(1, 57, 1), event(1, 125, 0), event(1, 24, 1), event(1, 100, 1),
    event(1, 16, 1), event(1, 126, 0), event(1, 30, 1), event(1, 126, 2), event(1, 24, 1), event(1, 30, 1),
]) + b"\x01" * 7


def input_cases():
    """Capability bitmaps, which devices count as a person, which reads are input, the hotkeys' bindings, keyboard and
    actions, against a made-up /sys/class/input and recorded event streams."""
    out = []
    root = tempfile.mkdtemp(prefix="apex-oledd-input-")
    files = input_files()
    place(root, files)
    patches = made_up_system(root)
    for patch in patches:
        patch.start()
    try:
        for node, *_ in DEVICES:
            for what in ("capabilities/key", "capabilities/rel", "properties"):
                caps = oledd.evdev_caps(f"/sys/class/input/{node}", what)
                out.append({"call": "evdev_caps", "args": {"files": files, "node": node, "what": what},
                            "result": [n for n in range(caps.bit_length()) if caps >> n & 1]})
        for ignore in (oledd.DEFAULTS["display"]["afk_ignore"], [], ["XBOX", ""]):
            for node, *_ in DEVICES:
                out.append({"call": "presence_wanted", "args": {"files": files, "node": node, "ignore": ignore},
                            "result": oledd.Presence.wanted(f"/sys/class/input/{node}", [s.lower() for s in ignore if s])})
        for config in HOTKEY_CONFIGS:
            cfg = oledd.load_config("/nonexistent")
            cfg["hotkeys"].update(config or {})
            keys = oledd.Hotkeys(types.SimpleNamespace(cfg=cfg), lambda a: None)
            fired, done = [], [False]
            r, w = os.pipe()
            os.write(w, HOTKEY_STREAM)
            os.close(w)
            real_read = os.read

            def read(fd, n):
                data = real_read(fd, n)
                done[0] = done[0] or not data
                return data
            keys.ctx = types.SimpleNamespace(cfg=cfg, stop=types.SimpleNamespace(is_set=lambda: done[0],
                                                                                 wait=lambda t: True))
            keys.on_action = fired.append
            with mock.patch.object(oledd.Hotkeys, "find_keyboard", staticmethod(lambda: "/fake/event26")), \
                    mock.patch("os.open", lambda *a: r), mock.patch("os.read", read):
                keys.run()
            with contextlib.suppress(OSError):
                os.close(r)  # run() closes it, unless nothing is bound
            # the bindings as pairs: their order matters, and a JSON object's keys may not keep theirs
            pairs = list(cfg["hotkeys"]["bindings"].items())
            args = {"modifier": cfg["hotkeys"]["modifier"], "bindings": pairs, "stream": HOTKEY_STREAM.hex()}
            out.append({"call": "hotkeys", "args": args,
                        "result": {"modifier": keys.mod, "bindings": [[c, str(a)] for c, a in keys.bindings.items()],
                                   "fired": [str(a) for a in fired]}})
        for name, drop in (("both", []), ("no-key-a", ["event26"]), ("none", ["event24", "event26"])):
            shown = {p: t for p, t in files.items() if not any(f"/{d}/" in p for d in drop)}
            place(root, {p: None for p in files})
            place(root, shown)
            out.append({"call": "find_keyboard", "args": {"files": shown, "name": name},
                        "result": oledd.Hotkeys.find_keyboard()})
        place(root, files)
        for name, data in [
            ("key down", event(4, 4, 30) + event(1, 30, 1) + SYN), ("key up", event(1, 30, 0) + SYN),
            ("autorepeat only", event(1, 30, 2) + SYN + event(1, 30, 2) + SYN),
            ("mouse motion", event(2, 0, -3) + event(2, 1, 1) + SYN), ("stick or touch", event(3, 0, 1200) + SYN),
            ("sync and scancodes only", SYN + event(4, 4, 30) + SYN), ("empty read", b""),
            ("trailing partial event", event(1, 30, 1) + b"\x00" * 7), ("partial key only", event(1, 30, 1)[:20]),
        ]:
            out.append({"call": "is_input", "args": {"name": name, "data": data.hex()},
                        "result": oledd.Presence.is_input(data)})
        out.append(presence_case(files))
    finally:
        for patch in reversed(patches):
            patch.stop()
        shutil.rmtree(root)
    return out


def presence_case(files):
    """Presence over a run of scans and reads, its nodes FIFOs in a folder of their own so writes reach it as input."""
    dev = tempfile.mkdtemp(prefix="apex-oledd-dev-")
    clock, logs, writers = [100.0], [], {}
    with mock.patch("time.monotonic", lambda: clock[0]):
        p = oledd.Presence(types.SimpleNamespace(), 5, ["ydotoold", "passthrough", "sunshine"],
                           lambda m: logs.append(m.replace(dev, "$DEV")))
        p.DEV = dev
        results = []

        def note(step, extra=None):
            results.append({"step": step, "watching": [n.replace(dev, "$DEV") for n in p.fds], "logs": logs[:],
                            "away": p.away(), "idle_for": round(p.idle_for(), 3), **(extra or {})})
            logs.clear()

        def writer(node):
            writers[node] = os.open(os.path.join(dev, node), os.O_WRONLY | os.O_NONBLOCK)

        try:
            p.scan()
            note("scan, no nodes")
            for node, *_ in DEVICES:
                os.mkfifo(os.path.join(dev, node))
            clock[0] = 103.0
            p.scan()
            for node in ("event3", "event17", "event26"):
                writer(node)
            note("scan, nodes made")
            clock[0] = 150.0
            p.scan()
            note("scan again")
            os.write(writers["event26"], event(1, 30, 1) + SYN)
            note("drain a keypress", {"input": p.drain(list(p.fds.values()))})
            os.write(writers["event17"], event(1, 30, 2) + SYN)
            note("drain autorepeat", {"input": p.drain(list(p.fds.values()))})
            clock[0] = 403.0
            note("five minutes on")
            os.close(writers.pop("event26"))
            os.write(writers["event3"], event(2, 0, 4))
            note("unplug and motion", {"input": p.drain(list(p.fds.values()))})
            clock[0] = 404.0
            p.scan()
            note("rescan finds it again")
        finally:
            p.close()
            for fd in writers.values():
                os.close(fd)
            shutil.rmtree(dev)
    return {"call": "presence", "args": {"files": files}, "result": results}


HEALTH, METRICS, SLOTS = ("http://127.0.0.1:8099/health", "http://127.0.0.1:8099/metrics",
                          "http://127.0.0.1:8090/slots")
OMP = {"412": "bun\0/usr/lib/omp/omp\0--resume\0"}
LIVE = {"state": "generating", "prompt_tokens": 40000}
SEEN = {"prompt_tokens": 40000, "output_tokens": 160, "decode_tok_s": 61.5}
GPU = {"gpu_util": 97, "gpu_power": 151.4, "gpu_temp": 71}
STATUS = {"model_up": True, "ctx_size": 131072, "gen_tok_s": 24.9, "gpu": {"util_pct": 99, "power_w": 140.2, "temp_c": 70}}
PREFILL = {"fraction": 0.4, "tokens_done": 979, "tokens_total": 2400, "tok_per_s": 850.5, "eta_s": 1.7, "elapsed_s": 1.1,
           "complete": False}
SLOT = {"n_prompt_tokens": 1000, "n_ctx": 131072, "is_processing": True, "next_token": [{"n_decoded": 0}]}
ALL = ["poll", "active", "render"]
# (name, qwen config, steps): each step is (now, what answers (pages by URL and qwen-status's output, None for
# nothing; procs by pid), what to do)
QWEN_CASES = [
    ("strata", {"backend": "strata"}, [
        (1000.0, {}, ALL),
        (1001.0, {"procs": OMP}, ALL),
        (1100.0, {}, ["active"]),
        (1125.0, {}, ["active", "render"]),
        (1130.0, {"procs": {}, "pages": {HEALTH: {"loaded": False},
                                         METRICS: {"live": {"state": "idle"}, "engine": {"max_context": 262144}}}}, ALL),
        (1131.0, {"pages": {METRICS: {"live": {"state": "reading"}}}}, ALL),
        (1132.0, {"pages": {HEALTH: {"loaded": True, "max_context": 262144},
                            METRICS: {"live": {"state": "reading", "prompt_total": 40000, "prompt_read": 0,
                                               "elapsed_s": 3.2}}}}, ALL),
        (1133.0, {"pages": {METRICS: {"live": {"state": "reading", "prompt_total": 40000, "prompt_read": 12000,
                                               "prefill_tok_s_mean": 3000, "elapsed_s": 4.2}}}}, ALL),
        (1134.0, {"pages": {METRICS: {"live": {**LIVE, "generated": 10}, "hardware": GPU, "requests": []}}}, ALL),
        (1135.0, {"pages": {METRICS: {"live": {**LIVE, "generated": 90}, "hardware": GPU}}}, ALL),
        (1136.5, {"pages": {METRICS: {"live": {**LIVE, "generated": 150}, "hardware": GPU}}}, ALL),
        (1137.0, {"pages": {METRICS: {"live": {"state": "idle"}, "hardware": {**GPU, "gpu_util": 3.5},
                                      "requests": [SEEN]}}}, ALL),
        (1146.0, {}, ["active"]),
        (1148.0, {}, ["active", "render"]),
        (1149.0, {"pages": {METRICS: None}}, ALL),
        (1150.0, {"pages": {HEALTH: "not json", METRICS: [1, 2]}}, ALL),
        (1151.0, {"pages": {HEALTH: [1], METRICS: {"live": {"state": "generating", "generated": 5}, "requests": "x",
                                                   "engine": {"max_context": 8192}}}}, ALL),
    ]),
    ("llama", {"backend": "llama"}, [
        (2000.0, {"status": {"model_up": False, "proxy_up": False}}, ALL),
        (2001.0, {"status": {"model_up": False, "proxy_up": True}}, ALL),
        (2002.0, {"pages": {SLOTS: [SLOT]}, "status": {**STATUS, "prefill": PREFILL}}, ALL),
        (2003.0, {"pages": {SLOTS: [{**SLOT, "next_token": [{"n_decoded": 20}]}]},
                  "status": {**STATUS, "prefill": {**PREFILL, "complete": True}}}, ALL),
        (2004.0, {"pages": {SLOTS: [{**SLOT, "is_processing": False, "next_token": []}]}}, ALL),
        (2005.0, {"pages": {SLOTS: []}, "status": {**STATUS, "gen_tok_s": None, "gpu": {}}}, ALL),
        (2006.0, {"pages": {SLOTS: {"n_prompt_tokens": 5, "n_ctx": 0, "is_processing": False,
                                    "next_token": {"a": 1}}}}, ALL),
        (2007.0, {"pages": {SLOTS: None}, "status": {**STATUS, "prefill": PREFILL}}, ALL),
        (2008.0, {"pages": {SLOTS: [{**SLOT, "next_token": [None]}]}, "status": {**STATUS, "prefill": PREFILL}}, ALL),
        (2009.0, {"status": "not json"}, ALL),
        (2010.0, {"status": [1, 2]}, ALL),
        (2011.0, {"status": None}, ALL),
    ]),
    ("no-slots", {"backend": "llama", "slots_url": ""}, [
        (2500.0, {"status": {**STATUS, "prefill": {"tokens_done": 979, "complete": False}}}, ALL),
        (2501.0, {"status": {**STATUS, "prefill": {**PREFILL, "complete": True}, "ctx_size": 0}}, ALL),
    ]),
    ("auto", {}, [
        (3000.0, {"status": {"model_up": True}}, ALL),
        (3001.0, {"status": {"model_up": False, "proxy_up": True}}, ALL),
        (3002.0, {"status": {"model_up": False, "proxy_up": False}, "procs": {"77": "/usr/bin/omp\0"}}, ALL),
        (3003.0, {"pages": {HEALTH: {}}, "procs": {}}, ALL),
        (3004.0, {"pages": {HEALTH: None}, "status": None}, ALL),
        (3005.0, {}, ["active", "render"]),
    ]),
    ("disabled", {"enabled": False, "strata_url": "http://127.0.0.1:8099/"}, [
        (4000.0, {"pages": {HEALTH: {"loaded": True}, METRICS: {"live": {"state": "reading"}}}}, ALL),
    ]),
    ("no-server-urls", {"strata_url": "", "command": "missing-status"}, [
        (4100.0, {}, ALL),
    ]),
]


def qwen_case(fonts, name, config, steps):
    """The model view over a scripted run of what the servers answered: each poll through QwenSource's own loop, with
    a stop event that ends it after one round and keeps the wait it chose."""
    import urllib.error
    import urllib.request
    cfg = oledd.load_config("/nonexistent")
    cfg["qwen"].update(config)
    pages, procs, status, clock, waits = {}, {}, [None], [0.0], []

    def urlopen(url, timeout=None):
        body = pages.get(url)
        if body is None:
            raise urllib.error.URLError("Connection refused")
        return io.BytesIO((body if isinstance(body, str) else json.dumps(body)).encode())

    def run(argv, *rest, **kwargs):
        if argv[0] in ("fc-query", "fc-match"):
            return fontconfig(argv)
        if list(argv) != ["qwen-status", "--json"] or status[0] is None:
            raise FileNotFoundError(2, "No such file or directory", argv[0])
        out = status[0] if isinstance(status[0], str) else json.dumps(status[0])
        return subprocess.CompletedProcess(argv, 0, stdout=out, stderr="")

    real_listdir, real_open = os.listdir, open

    def listdir(path="."):
        return [*procs, "self", "cpuinfo"] if path == "/proc" else real_listdir(path)

    def opened(path, *rest, **kwargs):
        parts = str(path).split("/")
        if str(path).startswith("/proc/") and parts[-1] == "cmdline":
            if parts[2] not in procs:
                raise FileNotFoundError(2, "No such file or directory", str(path))
            return io.BytesIO(procs[parts[2]].encode())
        return real_open(path, *rest, **kwargs)

    stop = types.SimpleNamespace(is_set=lambda: False, wait=lambda t: waits.append(t) or True)
    patches = [mock.patch("urllib.request.urlopen", urlopen), mock.patch("subprocess.run", run),
               mock.patch("time.time", lambda: clock[0]), mock.patch("os.listdir", listdir),
               mock.patch.object(oledd, "open", opened, create=True),
               mock.patch.object(threading.Thread, "start", lambda self: None)]
    for patch in patches:
        patch.start()
    try:
        source = oledd.QwenSource(types.SimpleNamespace(cfg=cfg, fonts=fonts, stop=stop))
        results = []
        for now, answers, actions in steps:
            clock[0] = now
            pages.update(answers.get("pages", {}))
            if "procs" in answers:
                procs.clear()
                procs.update(answers["procs"])
            if "status" in answers:
                status[0] = answers["status"]
            done = {}
            for action in actions:
                if action == "poll":
                    source._loop()
                    done["poll"] = [json.loads(json.dumps(source._view)), waits[-1]]
                elif action == "active":
                    done["active"] = source.active(now)
                else:
                    img = source.render(now)
                    done["render"] = None if img is None else frame(img)
            results.append(done)
    finally:
        for patch in reversed(patches):
            patch.stop()
    return {"call": "qwen", "args": {"name": name, "config": config, "steps": steps}, "result": results}


def frames_file(path, count, seed):
    frames = [apex.pack(noise(seed + i)) for i in range(count)]
    with open(path, "wb") as f:
        f.write(b"".join(frames))
    return frames


VIDEO_STATES = [
    ("start", {"anchor_pos": 0.0}, 1000.0, None),
    ("later", {"anchor_pos": 0.1}, 1000.2, None),
    ("last-frame", {"anchor_pos": 0.3}, 1000.0, None),
    ("past-the-end", {"anchor_pos": 0.4}, 1000.0, None),
    ("before-start", {"anchor_pos": -0.5}, 1000.0, None),
    ("just-before", {"anchor_pos": -0.01}, 1000.0, None),
    ("offset", {"anchor_pos": 0.0}, 1000.0, {"offset": 0.2}),
    ("slower", {"anchor_pos": 0.5}, 1000.0, {"fps": 12}),
    ("paused", {"playing": False, "anchor_pos": 0.1}, 1003.0, None),
    ("other-track", {"title": "Something else"}, 1000.0, None),
    ("second-needle", {"title": "the b-side (live)"}, 1000.0, None),
    ("missing-file", {"title": "Gone Song"}, 1000.0, None),
    ("empty-file", {"title": "Empty Song"}, 1000.0, None),
    ("disabled", {}, 1000.0, {"enabled": False}),
    ("stale", {"written_at": 970.0}, 1000.0, None),
]


def video_cases(cfg):
    out = []
    with tempfile.TemporaryDirectory() as folder:
        # a.fb holds frames 0-9 of the recording, b.fb 10-12
        frames = frames_file(os.path.join(folder, "a.fb"), 10, 40) + frames_file(os.path.join(folder, "b.fb"), 3, 60)
        open(os.path.join(folder, "empty.fb"), "wb").close()
        tracks = {"Song A": "$DIR/a.fb", "B-SIDE": "$DIR/missing.fb", "b-side": "$DIR/b.fb",
                  "Gone": "$DIR/missing.fb", "Empty": "$DIR/empty.fb"}
        for name, changes, now, video in VIDEO_STATES:
            state = {"title": "My Song A (remastered)", "playing": True, "anchor_wall": 1000.0, "written_at": 999.0,
                     **changes}
            conf = {k: dict(v) for k, v in cfg.items()}
            conf["video"]["tracks"] = {k: v.replace("$DIR", folder) for k, v in tracks.items()}
            conf["video"].update(video or {})
            path = os.path.join(folder, "state.json")
            with open(path, "w") as f:
                json.dump(state, f)
            source = oledd.VideoSource(types.SimpleNamespace(cfg=conf), path)
            active = source.active(now)
            fb = source.render(now) if active else None
            out.append({"call": "video", "args": {"name": name, "state": state, "now": now, "video": video,
                                                  "tracks": tracks},
                        "result": {"active": active, "frame": None if fb is None else frames.index(fb)}})
    return out


STAT = "cpu  {} 0 {} {} {} 0 5 0 0 0\ncpu0 1 2 3 4 5 6 7 8 9 10\n"
MEMINFO = ("MemTotal:       32000000 kB\nMemFree:         1000000 kB\nMemAvailable:   {} kB\n"
           "SwapCached:          0 kB\nSwapTotal:       8000000 kB\nSwapFree:        {} kB\n")
BASE = {
    "/proc/stat": STAT.format(100, 50, 1000, 20),
    "/proc/meminfo": MEMINFO.format(20000000, 7000000),
    "/proc/vmstat": "nr_free_pages 5\npswpin 100\npswpout 50\n",
    "/sys/class/hwmon/hwmon0/name": "acpitz\n",
    "/sys/class/hwmon/hwmon0/temp1_input": "30000\n",
    "/sys/class/hwmon/hwmon1/name": "coretemp\n",
    "/sys/class/hwmon/hwmon1/temp1_label": "Package id 0\n",
    "/sys/class/hwmon/hwmon1/temp1_input": "45500\n",
    "/sys/class/hwmon/hwmon1/temp2_label": "Core 0\n",
    "/sys/class/hwmon/hwmon1/temp2_input": "43000\n",
    "/sys/class/powercap/intel-rapl:0/energy_uj": "1000000\n",
    "/sys/bus/pci/devices/0000:00:02.0/vendor": "0x8086\n",
    "/sys/bus/pci/devices/0000:00:02.0/class": "0x030000\n",
    "/sys/bus/pci/devices/0000:01:00.0/vendor": "0x10de\n",
    "/sys/bus/pci/devices/0000:01:00.0/class": "0x030200\n",
    "/sys/bus/pci/devices/0000:01:00.0/power/runtime_status": "suspended\n",
}
SMI = ("nvidia-smi", "--query-gpu=temperature.gpu,power.draw,utilization.gpu,memory.used,memory.total",
       "--format=csv,noheader,nounits")
USER = ("loginctl", "show-user", "1000", "-p", "Display", "--value")
SESSIONS = ("loginctl", "list-sessions", "--no-legend")
GAMEMODE = ("gamemoded", "-s")
AWAKE = {"/sys/bus/pci/devices/0000:01:00.0/power/runtime_status": "active\n"}
# Each step: files changed (None removes one), commands' output (None: it can't run), the clocks, then one call.
STEPS = [
    ({}, {}, 1000.0, 1.0, "new"),
    ({"/proc/stat": STAT.format(160, 70, 1100, 30), "/sys/class/powercap/intel-rapl:0/energy_uj": "13500000\n",
      "/proc/vmstat": "pswpin 356\npswpout 50\n"}, {}, 1002.5, 3.5, "cpu_util"),
    ({}, {}, 1002.5, 3.5, "cpu_watts"),
    ({}, {}, 1002.5, 3.5, "swap_rate"),
    ({}, {}, 1002.5, 3.5, "mem"),
    ({}, {}, 1002.5, 3.5, "swap"),
    ({}, {}, 1002.5, 3.5, "cpu_temp"),
    ({}, {}, 1002.5, 3.5, "gpu_awake"),
    ({}, {SMI: "60, 80.00, 90, 1, 1\n"}, 1002.5, 3.5, "poll_gpu"),
    ({}, {}, 1003.0, 4.0, "render_idle"),
    (AWAKE, {SMI: "52, 31.45, 7, 2048, 24564\n"}, 1004.0, 10.0, "poll_gpu"),
    ({}, {SMI: "53, 40.10, 0, 4096, 24564\n"}, 1005.0, 20.0, "poll_gpu"),
    ({}, {SMI: "99, 99.0, 99, 9, 9\n"}, 1006.0, 30.0, "poll_gpu"),
    ({"/proc/stat": STAT.format(260, 80, 1150, 30)}, {}, 1007.0, 31.0, "render_idle"),
    ({}, {SMI: "[N/A], [N/A], [N/A], [N/A], [N/A]\n"}, 1008.0, 81.0, "poll_gpu"),
    ({}, {SMI: "48, 15.5, 3, 512\n"}, 1009.0, 150.0, "poll_gpu"),
    ({}, {SMI: None}, 1010.0, 220.0, "poll_gpu"),
    ({}, {SMI: "47, 12.25, 1, 300, 8192\n"}, 1011.0, 290.0, "poll_gpu"),
    ({"/proc/stat": STAT.format(300, 90, 1150, 30), "/sys/class/powercap/intel-rapl:0/energy_uj": "500\n"},
     {}, 1012.0, 291.0, "render_idle"),
    ({}, {USER: "2\n", ("loginctl", "show-session", "2", "-p", "LockedHint", "-p", "IdleHint"):
          "LockedHint=no\nIdleHint=yes\n"}, 1012.0, 291.0, "poll_session"),
    ({}, {USER: "\n", SESSIONS: "     c1 1000 miles -     tty2\n      3 1000 miles seat0 tty1\n",
          ("loginctl", "show-session", "3", "-p", "LockedHint", "-p", "IdleHint"): "LockedHint=yes\nIdleHint=no\n"},
     1012.0, 291.0, "poll_session"),
    ({}, {USER: "", SESSIONS: "     c1 1000 miles -     tty2\n"}, 1012.0, 291.0, "poll_session"),
    ({}, {USER: None}, 1012.0, 291.0, "poll_session"),
    ({}, {GAMEMODE: "gamemode is active\n"}, 1012.0, 291.0, "poll_gamemode"),
    ({}, {GAMEMODE: "gamemode is inactive\n"}, 1012.0, 291.0, "poll_gamemode"),
    ({}, {GAMEMODE: None}, 1012.0, 291.0, "poll_gamemode"),
    ({}, {}, 1012.0, 291.0, "cpu_util"),
    ({}, {}, 1012.0, 291.0, "swap_rate"),
    ({"/proc/meminfo": "MemTotal: 1000 kB\nMemAvailable: 400 kB\n"}, {}, 1013.0, 292.0, "swap"),
    ({}, {}, 1013.0, 292.0, "mem"),
    ({"/sys/class/hwmon/hwmon1/name": "k10temp\n", "/sys/class/hwmon/hwmon1/temp1_label": "Tctl\n"},
     {}, 1013.0, 292.0, "cpu_temp"),
    ({"/sys/class/hwmon/hwmon1/temp1_input": None}, {}, 1013.0, 292.0, "cpu_temp"),
    ({"/proc/stat": "cpu 1 2 x 4 5 6\n", "/proc/vmstat": "pswpin x\n"}, {}, 1014.0, 293.0, "cpu_util"),
    ({}, {}, 1014.0, 293.0, "swap_rate"),
    ({}, {}, 1014.0, 293.0, "render_idle"),
]
IDLE_CONFIGS = [None, {"idle": {"bars": ["swap", "disk"]}}, {"idle": {"bars": ["ram"]}},
                {"idle": {"bars": ["foo", "vram", "swap"]}, "fonts": {"ui_size": 12}}]


def made_up_system(root):
    """Patches that send apex-oledd's reads of /proc and /sys into `root`, and give the home folder a fixed size."""
    def inside(path):
        path = str(path)
        return root + path if path.startswith(("/proc/", "/sys/")) else path
    real_access, real_glob = os.access, oledd.glob.glob
    return [
        mock.patch.object(oledd, "open", lambda p, *a, **k: open(inside(p), *a, **k), create=True),
        mock.patch.object(oledd, "glob", types.SimpleNamespace(
            glob=lambda p: [x[len(root):] if x.startswith(root) else x for x in real_glob(inside(p))])),
        mock.patch("os.access", lambda p, mode: real_access(inside(p), mode)),
        mock.patch("os.statvfs", lambda p: types.SimpleNamespace(f_bavail=250, f_blocks=1000)),
        mock.patch("os.getuid", lambda: 1000),
    ]


def place(root, changes):
    for path, text in changes.items():
        full = root + path
        if text is None:
            if os.path.exists(full):
                os.remove(full)
            continue
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w") as f:
            f.write(text)


GAME_STEPS = [
    ({}, {}, 1000.0, 1.0, "new"),
    ({}, {}, 1000.0, 1.0, "game_new"),
    ({}, {}, 1000.0, 1.0, "game_active"),
    ({}, {GAMEMODE: "gamemode is active\n"}, 1000.5, 1.5, "poll_gamemode"),
    ({}, {}, 1000.5, 1.5, "game_active"),
    ({"/proc/stat": STAT.format(160, 70, 1100, 30)}, {}, 1001.0, 2.0, "render_game"),
    ({"/proc/vmstat": "pswpin 5000\npswpout 50\n"}, {}, 1001.5, 2.5, "render_game"),
    (AWAKE, {SMI: "62, 120.5, 97, 6000, 8192\n"}, 1002.0, 3.0, "poll_gpu"),
    ({}, {}, 1002.2, 3.2, "render_game", {"game_1.csv": [HEADER + "143.6,6.9,40\n", 1002.0]}),
    ({}, {}, 1002.6, 3.6, "render_game", {"game_1.csv": [HEADER + "143.6,6.9,40\n59.5,16.8,30\n", 1002.5]}),
    ({}, {}, 1003.0, 4.0, "render_game", {"game_1.csv": [HEADER + "1440.2,0.7,10\n", 1003.0]}),
    ({}, {}, 1012.0, 13.0, "render_game", {"game_1.csv": [HEADER + "99.9,10,10\n", 1012.0]}),
    ({}, {GAMEMODE: "gamemode is inactive\n"}, 1012.0, 13.0, "poll_gamemode"),
    ({}, {}, 1016.0, 17.0, "game_active"),
    ({"/proc/meminfo": "MemTotal: 1000 kB\n"}, {}, 1018.5, 19.5, "render_game",
     {"game_2.csv": ["fps\n75,13\n", 1016.0]}),
    ({}, {}, 1018.5, 19.5, "game_active"),
]


def sensors_case(fonts, idle, script=None):
    """The steps above against a made-up /proc and /sys, with the cfg's idle settings for each frame; a step's sixth
    item writes MangoHud logs (name -> [text, modified], or None to remove one)."""
    root = tempfile.mkdtemp(prefix="apex-oledd-sys-")
    commands, clock = {}, {"time": 0.0, "monotonic": 0.0}

    def run(argv, *rest, **kwargs):
        out = commands.get(tuple(argv), "")
        if out is None:
            raise FileNotFoundError(2, "No such file or directory", argv[0])
        return subprocess.CompletedProcess(argv, 0, stdout=out, stderr="")

    cfg = oledd.load_config("/nonexistent")
    for section, values in (idle or {}).items():
        cfg[section].update(values)
    logs_dir = os.path.join(root, "mangohud")
    cfg["game"]["mangohud_logs"] = logs_dir
    results, sensors, game = [], None, None
    patches = made_up_system(root) + [
        mock.patch("subprocess.run", run),
        mock.patch("time.time", lambda: clock["time"]), mock.patch("time.monotonic", lambda: clock["monotonic"]),
        mock.patch.object(threading.Thread, "start", lambda self: None),
    ]
    for patch in patches:
        patch.start()
    try:
        place(root, BASE)
        steps = []
        for changes, outputs, now, mono, call, *logs in script or STEPS:
            place(root, changes)
            commands.update(outputs)
            clock.update(time=now, monotonic=mono)
            logs = logs[0] if logs else {}
            write_logs(logs_dir, logs)
            if call == "new":
                sensors = oledd.Sensors()
                result = None
            elif call == "game_new":
                game = oledd.GameSource(types.SimpleNamespace(s=sensors, fonts=fonts, cfg=cfg))
                result = None
            elif call == "game_active":
                result = game.active(now)
            elif call == "render_game":
                result = frame(game.render(now))
            elif call == "render_idle":
                ctx = types.SimpleNamespace(s=sensors, fonts=fonts, cfg=cfg)
                source = oledd.IdleSource.__new__(oledd.IdleSource)
                source.ctx = ctx
                result = frame(source.render(now))
            elif call.startswith("poll_"):
                getattr(sensors, "_" + call)()
                result = {"poll_gpu": sensors.gpu, "poll_session": sensors.session,
                          "poll_gamemode": sensors.gamemode}[call]()
            else:
                result = getattr(sensors, call)()
            steps.append({"files": changes, "commands": [[list(k), v] for k, v in outputs.items()],
                          "time": now, "monotonic": mono, "call": call, "logs": logs})
            results.append(result)
    finally:
        for patch in reversed(patches):
            patch.stop()
        shutil.rmtree(root)
    return {"call": "sensors", "args": {"base": BASE, "steps": steps, "idle": idle}, "result": results}


class Timeline:
    """The loop's clock, moved only by its waits, firing the scripted events as it passes them."""

    def __init__(self, start, events):
        self.now, self.events = start, sorted(events, key=lambda e: e[0])
        self.stop, self.wake = FakeEvent(self, "stop"), FakeEvent(self, "wake")
        self.apply = None

    def advance(self, until, watch):
        while self.events and self.events[0][0] <= until:
            when, *event = self.events.pop(0)
            self.now = max(self.now, when)
            self.apply(event)
            if watch.flag:
                return
        self.now = max(self.now, until)


class FakeEvent:
    def __init__(self, timeline, name):
        self.timeline, self.name, self.flag = timeline, name, False

    def set(self):
        self.flag = True

    def clear(self):
        self.flag = False

    def is_set(self):
        return self.flag

    def wait(self, timeout=None):
        if not self.flag:
            self.timeline.advance(self.timeline.now + timeout, self)
        return self.flag


PANEL = bytes([0x06, 0xC0, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x09, 0xF2, 0x96, 0x82, 0x02, 0xB1, 0x02, 0xC0])
# hotkeys and absence detection off (they read real input devices); the model servers are never polled here (that's
# a thread of its own), so the model view stays quiet
LOOP_CONFIG = {"display": {"afk_minutes": 0}, "hotkeys": {"enabled": False}, "game": {"mangohud_logs": "$DIR/mangohud"}}


def toml(sections):
    def value(v):
        if isinstance(v, bool):
            return "true" if v else "false"
        if isinstance(v, dict):
            return "{" + ", ".join(f"{json.dumps(k)} = {value(x)}" for k, x in v.items()) + "}"
        return json.dumps(v)
    return "".join(f"[{name}]\n" + "".join(f"{k} = {value(v)}\n" for k, v in values.items())
                   for name, values in sections.items())
SESSION = ("loginctl", "show-session", "2", "-p", "LockedHint", "-p", "IdleHint")


def loop_case(name, events, end, extra=None, only=None):
    """apex-oledd's own loop, from start to a stop at `end`, with `events` (time, kind, ...) along the way: a socket
    command, the keyboard unplugged or back, the session locked or not, gamemode on or off, a MangoHud log or the
    music player's state written. $DIR in the config is the loop's folder, which holds a.fb, 10 frames of video."""
    folder = tempfile.mkdtemp(prefix="apex-oledd-loop-")
    hidraw = os.path.join(folder, "hidraw")
    os.makedirs(os.path.join(hidraw, "hidraw2", "device"))
    with open(os.path.join(hidraw, "hidraw2", "device", "uevent"), "w") as f:
        f.write("HID_ID=0003:00001038:00001640\n")
    with open(os.path.join(hidraw, "hidraw2", "device", "report_descriptor"), "wb") as f:
        f.write(PANEL)
    sections = {k: dict(v) for k, v in LOOP_CONFIG.items()}
    for section, values in (extra or {}).items():
        sections.setdefault(section, {}).update(values)
    config = toml(sections)
    with open(os.path.join(folder, "config.toml"), "w") as f:
        f.write(config.replace("$DIR", folder))
    frames_file(os.path.join(folder, "a.fb"), 10, 40)
    nowplaying = os.path.join(folder, "state.json")
    timeline = Timeline(1000.0, events + [(end, "stop")])
    sent, replies, plugged, commands, fd = [], [], [True], {}, os.open("/dev/null", os.O_RDONLY)
    holder = {}

    def apply(event):
        kind = event[0]
        if kind == "stop":
            timeline.stop.set()
            timeline.wake.set()
        elif kind == "cmd":
            try:  # as Server.run answers a connection
                reply = holder["server"].handle(event[1])
            except (OSError, ValueError) as e:
                reply = {"ok": False, "error": str(e)}
            replies.append([timeline.now, json.loads(json.dumps(reply))])
        elif kind == "plug":
            plugged[0] = event[1]
        elif kind == "session":
            commands[USER] = "2\n"
            commands[SESSION] = f"LockedHint={event[1]}\nIdleHint={event[2]}\n"
            holder["ctx"].s._poll_session()
        elif kind == "gamemode":
            commands[GAMEMODE] = f"gamemode is {'active' if event[1] else 'inactive'}\n"
            holder["ctx"].s._poll_gamemode()
        elif kind == "mangohud":
            write_logs(os.path.join(folder, "mangohud"), {event[1]: [event[2], timeline.now]})
        elif kind == "nowplaying":
            with open(nowplaying, "w") as f:
                f.write(state_text(event[1]))
            os.utime(nowplaying, (timeline.now, timeline.now))
    timeline.apply = apply

    class Context(oledd.Context):
        def __init__(self, cfg):
            super().__init__(cfg)
            self.stop, self.wake = timeline.stop, timeline.wake
            holder["ctx"] = self

    class Server(oledd.Server):
        def __init__(self, ctx):
            threading.Thread.__init__(self, daemon=True)
            self.ctx = ctx
            holder["server"] = self

        def start(self):
            pass

    def sys_path(path):
        return str(path).replace("/sys/class/hidraw", hidraw) if plugged[0] else str(path).replace("/sys/class/hidraw", "/nonexistent")

    def ioctl(target, request, arg=0, *rest):
        if not plugged[0]:
            raise OSError(19, "No such device")
        sent.append([timeline.now, bytes(arg)[2:642].hex()])
        return len(arg)

    def run(argv, *rest, **kwargs):
        if argv[0] in ("fc-query", "fc-match"):
            return fontconfig(argv)
        return subprocess.CompletedProcess(argv, 0, stdout=commands.get(tuple(argv), ""), stderr="")

    real_glob = apex.glob.glob
    args = types.SimpleNamespace(config=os.path.join(folder, "config.toml"), device=None, only=only, preview=None,
                                 verbose=True)
    patches = [
        mock.patch.object(oledd, "Context", Context), mock.patch.object(oledd, "Server", Server),
        mock.patch.object(oledd, "FONT_DIRS", [FONTS]), mock.patch("subprocess.run", run),
        mock.patch.object(oledd.LyricsSource.__init__, "__defaults__", (nowplaying,)),
        mock.patch.object(oledd.VideoSource.__init__, "__defaults__", (nowplaying,)),
        mock.patch.object(threading.Thread, "start", lambda self: None),
        mock.patch("signal.signal", lambda *a: None), mock.patch("time.time", lambda: timeline.now),
        mock.patch("time.monotonic", lambda: timeline.now - 900.0),
        mock.patch("os.open", lambda path, flags, *r: fd if str(path).startswith("/dev/hidraw") else os.open(path, flags, *r)),
        mock.patch("os.close", lambda f: None if f == fd else os.close(f)), mock.patch("fcntl.ioctl", ioctl),
        mock.patch.object(apex, "glob", types.SimpleNamespace(
            glob=lambda p: [x.replace(hidraw, "/sys/class/hidraw") for x in real_glob(sys_path(p))])),
        mock.patch.object(apex, "open", lambda p, *a, **k: open(sys_path(p), *a, **k), create=True),
    ]
    root = os.path.join(folder, "root")
    base = {**BASE, **input_files()}
    place(root, base)
    patches += made_up_system(root)
    out = io.StringIO()
    try:
        for patch in patches:
            patch.start()
        with contextlib.redirect_stdout(out):
            oledd.run(args)
    finally:
        for patch in reversed(patches):
            patch.stop()
        shutil.rmtree(folder)
    return {"call": "loop", "args": {"name": name, "base": base, "events": events, "end": end, "config": config,
                                     "only": only},
            "result": {"log": out.getvalue(), "sent": sent, "replies": replies}}


FB = apex.pack(noise(11)).hex()
LOOPS = [
    ("idle-only", [], 1004.5),
    ("notify-lines", [(1001.2, "cmd", {"cmd": "notify", "lines": ["Hello", "world"], "secs": 2})], 1005.0),
    ("notify-frame-and-clear", [(1000.5, "cmd", {"cmd": "notify", "fb": base64.b64encode(bytes.fromhex(FB)).decode()}),
                                (1002.0, "cmd", {"cmd": "clear"})], 1004.0),
    ("notify-inverted-centred", [(1000.3, "cmd", {"cmd": "notify", "lines": ["Inverted"], "align": "center",
                                                  "invert": True, "secs": "1.5"})], 1003.0),
    ("notify-bad", [(1000.3, "cmd", {"cmd": "notify", "secs": "soon"}),
                    (1000.4, "cmd", {"cmd": "notify", "fb": "AAAA"}), (1000.5, "cmd", {"cmd": "bogus"}),
                    (1000.6, "cmd", {})], 1001.0),
    ("release-and-resume", [(1001.0, "cmd", {"cmd": "release", "secs": 2}), (1002.0, "cmd", {"cmd": "frame"}),
                            (1004.1, "cmd", {"cmd": "status"}), (1005.0, "cmd", {"cmd": "release"}),
                            (1006.0, "cmd", {"cmd": "resume"})], 1008.0),
    ("actions", [(1000.5, "cmd", {"cmd": "action", "action": "mode:idle"}),
                 (1002.0, "cmd", {"cmd": "status"}), (1003.0, "cmd", {"cmd": "action", "action": "blank"}),
                 (1005.0, "cmd", {"cmd": "frame"}), (1006.0, "cmd", {"cmd": "action", "action": "blank"}),
                 (1008.0, "cmd", {"cmd": "action", "action": "mode:"}), (1009.0, "cmd", {"cmd": "action", "action": "x"}),
                 (1009.5, "cmd", {"cmd": "action"})], 1011.0),
    ("locked", [(1001.5, "session", "yes", "no"), (1003.0, "cmd", {"cmd": "notify", "lines": ["Locked?"]}),
                (1004.0, "cmd", {"cmd": "status"}), (1005.5, "session", "no", "no")], 1008.0),
    ("idle-hint", [(1001.5, "session", "no", "yes"), (1003.2, "cmd", {"cmd": "notify", "lines": ["Through idle"],
                                                                     "secs": 1})], 1006.0,
     {"display": {"blank_on_idle": True}}),
    ("unplugged", [(1001.5, "plug", False), (1010.0, "cmd", {"cmd": "status"}), (1040.0, "plug", True)], 1075.0),
    ("no-shift", [(1000.5, "cmd", {"cmd": "notify", "lines": ["Still"]})], 1003.0, {"display": {"burnin_shift": 0}}),
    ("notify-only", [(1002.0, "cmd", {"cmd": "notify", "lines": ["Only"], "secs": 1})], 1005.0, None, "notify"),
    ("bigger-ui", [], 1002.0, {"fonts": {"ui_size": 11}, "idle": {"bars": ["swap", "ram"]}}),
    ("lyrics-song", [(1000.5, "nowplaying", {**PLAYING, "anchor_wall": 1000.5, "anchor_pos": 9.0, "written_at": 1000.5}),
                     (1003.0, "cmd", {"cmd": "status"}),
                     (1004.0, "nowplaying", {**PLAYING, "playing": False, "anchor_pos": 12.5, "written_at": 1004.0}),
                     (1005.0, "cmd", {"cmd": "status"})], 1007.0, {"lyrics": {"pause_hold": 2.0}}),
    ("pinned-lyrics-without-music", [(1000.5, "cmd", {"cmd": "action", "action": "mode:lyrics"}),
                                     (1002.0, "cmd", {"cmd": "status"})], 1003.5),
    ("video-track", [(1000.2, "nowplaying", {"title": "Song A", "artist": "", "playing": True, "anchor_wall": 1001.0,
                                             "anchor_pos": 0.0, "written_at": 1000.2}),
                     (1001.0, "cmd", {"cmd": "status"}),
                     (1001.5, "nowplaying", {"title": "Song A", "artist": "", "playing": False, "anchor_pos": 1.3,
                                             "written_at": 1001.5})], 1002.5,
     {"video": {"tracks": {"Song A": "$DIR/a.fb"}}}),
    ("game-fps", [(1000.5, "mangohud", "game.csv", HEADER + "120.2,8,40\n"),
                  (1001.4, "mangohud", "game.csv", HEADER + "120.2,8,40\n118.7,8,41\n"),
                  (1002.3, "mangohud", "game.csv", HEADER + "120.2,8,40\n118.7,8,41\n59.9,16,70\n"),
                  (1003.0, "cmd", {"cmd": "status"})], 1008.0),
    ("gamemode", [(1000.5, "gamemode", True), (1002.0, "cmd", {"cmd": "status"}), (1003.0, "gamemode", False)],
     1005.0),
    ("hotkeys-and-afk", [(1003.0, "cmd", {"cmd": "status"})], 1004.0,
     {"hotkeys": {"enabled": True}, "display": {"afk_minutes": 2.5}}),
    ("nothing-bound", [(1001.0, "cmd", {"cmd": "status"})], 1002.0,
     {"hotkeys": {"enabled": True, "modifier": "RightAlt", "bindings": {}}, "display": {"afk_minutes": "soon"}}),
]


if __name__ == "__main__":
    with mock.patch.object(oledd, "FONT_DIRS", [FONTS]), mock.patch("subprocess.run", fontconfig):
        found = cases()
        fonts = oledd.Fonts(oledd.load_config("/nonexistent"))
        for size in (10, 12):
            fonts.get(size)  # opened while fontconfig is the stand-in
    found += [sensors_case(fonts, idle) for idle in IDLE_CONFIGS]
    found.append(sensors_case(fonts, None, GAME_STEPS))
    found += [loop_case(*loop) for loop in LOOPS]
    with open(os.path.join(HERE, "tests", "daemon.json"), "w") as f:
        json.dump(found, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"{len(found)} cases")
