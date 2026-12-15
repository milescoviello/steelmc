#!/usr/bin/env python3
"""Record what apex-oledd's building blocks return for the inputs below into tests/daemon.json, for the Rust daemon to
match (see record_fixtures.py for the command line's). Text uses the fonts in tests/fonts and fontconfig's recorded
answers about them, so recordings are the same on any machine. Run it after changing apex-oledd; CI checks the file
is current."""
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
    for name, text in CONFIGS.items():
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "config.toml")
            if text is not None:
                with open(path, "w") as f:
                    f.write(text)
            add("load_config", {"name": name, "toml": text}, oledd.load_config(path))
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


def sensors_case(fonts, idle):
    """The steps above against a made-up /proc and /sys, with the cfg's idle settings for each frame."""
    root = tempfile.mkdtemp(prefix="apex-oledd-sys-")
    files, commands, clock = {}, {}, {"time": 0.0, "monotonic": 0.0}

    def place(changes):
        for path, text in changes.items():
            full = root + path
            if text is None:
                if os.path.exists(full):
                    os.remove(full)
                continue
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "w") as f:
                f.write(text)

    def inside(path):
        return root + path if str(path).startswith("/") else path

    def run(argv, *rest, **kwargs):
        out = commands.get(tuple(argv), "")
        if out is None:
            raise FileNotFoundError(2, "No such file or directory", argv[0])
        return subprocess.CompletedProcess(argv, 0, stdout=out, stderr="")

    cfg = oledd.load_config("/nonexistent")
    for section, values in (idle or {}).items():
        cfg[section].update(values)
    results, sensors = [], None
    real_access, real_glob = os.access, oledd.glob.glob
    patches = [
        mock.patch.object(oledd, "open", lambda p, *a, **k: open(inside(p), *a, **k), create=True),
        mock.patch.object(oledd, "glob", types.SimpleNamespace(
            glob=lambda p: [x[len(root):] for x in real_glob(inside(p))])),
        mock.patch("os.access", lambda p, mode: real_access(inside(p), mode)),
        mock.patch("subprocess.run", run), mock.patch("os.getuid", lambda: 1000),
        mock.patch("time.time", lambda: clock["time"]), mock.patch("time.monotonic", lambda: clock["monotonic"]),
        mock.patch("os.statvfs", lambda p: types.SimpleNamespace(f_bavail=250, f_blocks=1000)),
        mock.patch.object(threading.Thread, "start", lambda self: None),
    ]
    for patch in patches:
        patch.start()
    try:
        place(BASE)
        files.update(BASE)
        steps = []
        for changes, outputs, now, mono, call in STEPS:
            place(changes)
            commands.update(outputs)
            clock.update(time=now, monotonic=mono)
            if call == "new":
                sensors = oledd.Sensors()
                result = None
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
                          "time": now, "monotonic": mono, "call": call})
            results.append(result)
    finally:
        for patch in reversed(patches):
            patch.stop()
        shutil.rmtree(root)
    return {"call": "sensors", "args": {"base": BASE, "steps": steps, "idle": idle}, "result": results}


if __name__ == "__main__":
    with mock.patch.object(oledd, "FONT_DIRS", [FONTS]), mock.patch("subprocess.run", fontconfig):
        found = cases()
        fonts = oledd.Fonts(oledd.load_config("/nonexistent"))
        for size in (10, 12):
            fonts.get(size)  # opened while fontconfig is the stand-in
    found += [sensors_case(fonts, idle) for idle in IDLE_CONFIGS]
    with open(os.path.join(HERE, "tests", "daemon.json"), "w") as f:
        json.dump(found, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"{len(found)} cases")
