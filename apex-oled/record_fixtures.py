#!/usr/bin/env python3
"""Record apex-oled's panel traffic, daemon conversation and output for every case below into tests/fixtures.json,
for the Rust apex-oled to replay (see hid/record.py). Each case runs against a made-up /sys/class/hidraw, a stand-in
apex-oledd on a socket, and a clock that moves only when the tool waits. Run it after changing apex-oled; CI checks
the file is current."""
import io
import json
import os
import random
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import types
import warnings
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from unittest import mock

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path[:0] = [os.path.join(HERE, "..", "hid")]

import record  # noqa: E402

_loader = SourceFileLoader("apex_oled", os.path.join(HERE, "apex-oled"))
apex = module_from_spec(spec_from_loader(_loader.name, _loader))
_loader.exec_module(apex)

SYS = "/sys/class/hidraw"
real_open, real_close, real_glob = os.open, os.close, apex.glob.glob


def panel_descriptor(length):
    return bytes([0x06, 0xC0, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x09, 0xF2, 0x96, length & 0xFF, length >> 8, 0xB1, 0x02, 0xC0])


KEYBOARD = bytes.fromhex("05010906a101050719e029e715002501750195088102c0")
# (node, vendor:product, report descriptor) for each made-up hidraw node
SYSTEMS = {
    "full": [("hidraw0", "1038:1640", KEYBOARD), ("hidraw1", "046d:c52b", panel_descriptor(642)),
             ("hidraw2", "1038:1640", panel_descriptor(642)), ("hidraw3", "1038:1640", panel_descriptor(100))],
    "tkl": [("hidraw5", "1038:1642", KEYBOARD), ("hidraw6", "1038:1642", panel_descriptor(644))],
    "none": [("hidraw0", "046d:c52b", KEYBOARD)],
}


def build(root, nodes):
    for name, ids, descriptor in nodes:
        vendor, product = ids.split(":")
        os.makedirs(os.path.join(root, name, "device"))
        with open(os.path.join(root, name, "device", "uevent"), "w") as f:
            f.write(f"DRIVER=hid-generic\nHID_ID=0003:0000{vendor.upper()}:0000{product.upper()}\n")
        with open(os.path.join(root, name, "device", "report_descriptor"), "wb") as f:
            f.write(descriptor)


class Daemon(threading.Thread):
    """A stand-in apex-oledd: answers each command from `replies` (by its cmd) and keeps the conversation."""

    def __init__(self, path, replies):
        super().__init__(daemon=True)
        self.replies, self.conversation = replies, []
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.bind(path)
        self.sock.listen(8)

    def run(self):
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            with conn:
                data = b""
                while not data.endswith(b"\n"):
                    chunk = conn.recv(65536)
                    if not chunk:
                        break
                    data += chunk
                request = data.decode()
                reply = self.replies.get(json.loads(request)["cmd"], {})
                text = json.dumps(reply) + "\n"
                self.conversation.append([request, text])
                conn.sendall(text.encode())

    def stop(self):
        self.sock.close()


PICTURES = os.path.join(HERE, "tests", "pictures")  # made once from noise and gradients, in every layout Pillow opens
# Fonts for the text cases: DejaVu and per-script Noto faces cut down to the characters below (their licences are in
# their name tables), and what fontconfig says about them, so text comes out the same on any machine.
FONTS = os.path.join(HERE, "tests", "fonts")
with open(os.path.join(FONTS, "fontconfig.json")) as _f:
    FONTCONFIG = {tuple(a.replace("$FONTS", FONTS) for a in argv): out.replace("$FONTS", FONTS) for argv, out in json.load(_f)}
RAQM_VERSION = "0.10.1"
real_run = subprocess.run
if not apex.RAQM:
    raise SystemExit("record_fixtures.py needs Pillow with raqm (libraqm, and FriBiDi to load it)")


def case(name, argv, on="full", daemon=None, files=None, pictures=(), send_cost=0.0, interrupt_after=None, denied=False,
         stdin="", shell=(), program="apex-oled", ffmpeg=b""):
    """One command line. `daemon` maps commands to the stand-in daemon's replies; None means no daemon runs. `files`
    and `pictures` (from tests/pictures) are put in $DIR first. `stdin` is what it reads, and `shell` what each shell
    command it runs prints, in turn. Ctrl-C comes in the middle of sleep number `interrupt_after`. `program` video2fb
    runs tools/video2fb instead, with `ffmpeg` what the stand-in ffmpeg prints."""
    root = tempfile.mkdtemp(prefix="apex-oled-sys-")
    folder = tempfile.mkdtemp(prefix="apex-oled-files-")
    build(root, SYSTEMS[on])
    for file, data in (files or {}).items():
        with open(os.path.join(folder, file), "wb") as f:
            f.write(data)
    for picture in pictures:
        shutil.copy(os.path.join(PICTURES, picture), folder)
    sock_path = os.path.join(folder, "apex-oledd.sock")
    stand_in = Daemon(sock_path, daemon) if daemon is not None else None
    if stand_in:
        stand_in.start()
    fd = real_open("/dev/null", os.O_RDONLY)
    opened, now, sleeps, handlers = [], [1000.0], [0], {}

    def open_node(path, flags, *rest):
        if not str(path).startswith("/dev/hidraw"):
            return real_open(path, flags, *rest)
        if denied:
            raise PermissionError(13, "Permission denied", path)
        opened.append(path)
        return fd

    def ioctl(target, request, arg=0, *rest):
        now[0] += send_cost
        return len(arg)

    def sleep(seconds):
        now[0] += seconds
        sleeps[0] += 1
        if sleeps[0] == interrupt_after:
            if 2 in handlers:
                handlers[2](2, None)  # Ctrl-C, mid-sleep, to the handler the tool set
            raise KeyboardInterrupt

    def sys_open(path, *rest, **kwargs):
        return open(str(path).replace(SYS, root), *rest, **kwargs)

    commands, piped = [], []

    def popen(argv, *rest, **kwargs):
        piped.append([a.replace(folder, "$DIR") for a in argv])
        return types.SimpleNamespace(stdout=io.BytesIO(ffmpeg), wait=lambda: 0)

    def run(argv, *rest, **kwargs):
        if kwargs.get("shell"):
            commands.append(argv)
            out = shell[len(commands) - 1]
        elif argv[0] in ("fc-query", "fc-match"):
            out = FONTCONFIG.get(tuple(argv), "")
        else:
            return real_run(argv, *rest, **kwargs)
        return subprocess.CompletedProcess(argv, 0, stdout=out, stderr="")

    apex._Faces._registry.clear()
    fake_glob = types.SimpleNamespace(glob=lambda p: [x.replace(root, SYS) for x in real_glob(p.replace(SYS, root))])
    argv = [a.replace("$DIR", folder) for a in argv]

    def call():
        try:
            if program == "video2fb":
                video2fb.main()
            else:
                apex.main()
        except SystemExit as e:
            if isinstance(e.code, str):
                print(e.code, file=sys.stderr)
                return 1
            return e.code or 0
        return 0

    patches = [
        mock.patch("os.open", open_node), mock.patch("os.close", lambda f: None if f == fd else real_close(f)),
        mock.patch("fcntl.ioctl", ioctl), mock.patch("time.monotonic", lambda: now[0]), mock.patch("time.sleep", sleep),
        mock.patch("signal.signal", lambda sig, handler: handlers.__setitem__(sig, handler)),
        mock.patch.object(sys, "argv", [program] + argv), mock.patch.object(apex, "SOCKET_PATH", sock_path),
        mock.patch("subprocess.Popen", popen),
        mock.patch.object(apex, "glob", fake_glob), mock.patch.object(apex, "open", sys_open, create=True),
        mock.patch("subprocess.run", run), mock.patch.object(apex, "FONT_DIRS", [FONTS]),
        mock.patch.object(apex.features, "version", lambda feature: RAQM_VERSION),
        mock.patch.object(sys, "stdin", io.TextIOWrapper(io.BytesIO(stdin.encode()), encoding="utf-8", newline=None)),
    ]
    try:
        for patch in patches:
            patch.start()
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            result = record.run(name, argv, call, record.Tracer(fd))
    finally:
        for patch in reversed(patches):
            patch.stop()
        real_close(fd)
        if stand_in:
            stand_in.stop()
    for key in ("stdout", "stderr"):
        result[key] = result[key].replace(folder, "$DIR")
    result["argv"] = [a.replace(folder, "$DIR") for a in result["argv"]]
    result.update(system=[[n, ids, d.hex()] for n, ids, d in SYSTEMS[on]], files={k: v.hex() for k, v in (files or {}).items()},
                  pictures=list(pictures), opened=opened,
                  denied=denied, daemon=stand_in.conversation if stand_in else None, send_cost=send_cost,
                  interrupt_after=interrupt_after, stdin=stdin, shell=list(shell), commands=commands,
                  program=program, ffmpeg=ffmpeg.hex(), piped=piped,
                  made={f: open(os.path.join(folder, f), "rb").read().hex() for f in sorted(os.listdir(folder))
                        if f not in (files or {}) and f not in pictures and f != "apex-oledd.sock"})
    shutil.rmtree(root)
    shutil.rmtree(folder)
    return result


_video = SourceFileLoader("video2fb", os.path.join(HERE, "tools", "video2fb"))
video2fb = module_from_spec(spec_from_loader(_video.name, _video))
_video.exec_module(video2fb)
_greys = random.Random(12)
GREYS = bytes(_greys.randrange(256) for _ in range(3 * 5120 + 100))  # three frames and a cut-off one

RUNNING = {"status": {"source": "idle"}, "notify": {"ok": True}, "clear": {"ok": True}, "release": {"ok": True},
           "resume": {"ok": True}, "action": {"mode": "lyrics", "blanked": True}}
_frames = random.Random(11)
FRAMES = bytes(_frames.randrange(256) for _ in range(3 * 640))

CASES = [
    case("video2fb", ["$DIR/clip.mp4", "$DIR/out.fb"], program="video2fb", ffmpeg=GREYS),
    case("video2fb-width", ["$DIR/my clip.mkv", "$DIR/out.fb", "--fit", "width", "--fps", "12.5", "--threshold", "60"],
         program="video2fb", ffmpeg=GREYS),
    case("video2fb-stretch-inverted", ["$DIR/clip.mp4", "$DIR/out.fb", "--fit", "stretch", "--fps", "25", "--invert"],
         program="video2fb", ffmpeg=GREYS[:5120]),
    case("video2fb-no-frames", ["$DIR/clip.mp4", "$DIR/out.fb"], program="video2fb", ffmpeg=GREYS[:100]),
    case("clear", ["clear"]),
    case("clear-tkl", ["clear"], on="tkl"),
    case("clear-no-keyboard", ["clear"], on="none"),
    case("clear-no-permission", ["clear"], denied=True),
    case("clear-device", ["--device", "/dev/hidraw2", "clear"]),
    case("clear-device-after", ["clear", "--device", "/dev/hidraw2"]),
    case("clear-device-not-the-panel", ["clear", "--device", "/dev/hidraw3"]),
    case("clear-through-the-daemon", ["clear"], daemon=RUNNING),
    case("clear-direct-beside-the-daemon", ["clear", "--direct"], daemon=RUNNING),
    case("mode", ["mode"], daemon=RUNNING),
    case("mode-named", ["mode", "lyrics"], daemon=RUNNING),
    case("mode-cycle", ["mode", "--cycle"], daemon=RUNNING),
    case("mode-unknown-reply", ["mode", "game"], daemon=dict(RUNNING, action={"error": "no such mode"})),
    case("mode-no-daemon", ["mode", "idle"]),
    case("mode-no-daemon-no-keyboard", ["mode", "idle"], on="none"),
    case("blank-off", ["blank"], daemon=RUNNING),
    case("blank-on", ["blank"], daemon=dict(RUNNING, action={"blanked": False})),
    case("blank-no-daemon", ["blank"]),
    case("play", ["play", "$DIR/clip.fb"], files={"clip.fb": FRAMES}),
    case("play-slow", ["play", "$DIR/clip.fb", "--fps", "2.5"], files={"clip.fb": FRAMES}),
    case("play-late", ["play", "$DIR/clip.fb", "--fps", "60"], files={"clip.fb": FRAMES}, send_cost=0.02),
    case("play-beside-the-daemon", ["play", "$DIR/clip.fb"], files={"clip.fb": FRAMES}, daemon=RUNNING),
    case("play-loop-until-ctrl-c", ["play", "$DIR/clip.fb", "--loop"], files={"clip.fb": FRAMES}, daemon=RUNNING,
         interrupt_after=7),
    case("play-ctrl-c", ["play", "$DIR/clip.fb"], files={"clip.fb": FRAMES}, daemon=RUNNING, interrupt_after=2),
    case("play-partial-frame", ["play", "$DIR/clip.fb"], files={"clip.fb": FRAMES[:1000]}),
    case("play-empty", ["play", "$DIR/clip.fb"], files={"clip.fb": b""}),
    case("play-no-keyboard", ["play", "$DIR/clip.fb"], on="none", files={"clip.fb": FRAMES}, daemon=RUNNING),
    case("usage-no-command", []),
    case("usage-unknown-align", ["--align", "middle", "clear"]),
]
NAMES = sorted(os.listdir(PICTURES))
INVERTED = ["wide-rgb.png", "alpha-rgba.png", "tall-palette.png", "deep-grey.png", "one-bit.png", "photo.jpg"]
CASES += [case(f"image-{n.replace('.', '-')}", ["image", f"$DIR/{n}"], pictures=[n]) for n in NAMES]
CASES += [case(f"image-inverted-{n.replace('.', '-')}", ["image", "--invert", f"$DIR/{n}"], pictures=[n]) for n in INVERTED]
CASES += [
    case("image-through-the-daemon", ["image", "$DIR/gradient-rgb.png"], pictures=["gradient-rgb.png"], daemon=RUNNING),
    case("image-through-the-daemon-inverted", ["--invert", "--notify", "3", "image", "$DIR/alpha-rgba.png"],
         pictures=["alpha-rgba.png"], daemon=RUNNING),
    case("image-tkl", ["image", "$DIR/gradient-rgb.png"], on="tkl", pictures=["gradient-rgb.png"]),
]

TEXTS = {
    "latin": "Hello, world!", "kerning": "AVATAR Wave To", "accents": "café naïve Ünïcödé",
    "combining": "cafe\u0301 nai\u0308ve", "punctuation": "\u201cQuoted\u201d \u2013 yes\u2026 \u2018single\u2019",
    "digits": "12:34 \u2014 56% 0.5°", "hebrew": "שלום עולם", "mixed-hebrew": "Hello שלום world",
    "hebrew-number": "שלום 123 עולם", "arabic": "مرحبا بالعالم", "mixed-arabic": "Song أغنية 2", "cjk": "日本語のテキスト",
    "mixed-cjk": "Song 歌曲名 Title", "thai": "สวัสดีครับ", "devanagari": "नमस्ते दुनिया", "snowman": "Snow ☃ man",
    "flags": "\U0001F1EF\U0001F1F5\U0001F1FA\U0001F1F8", "nothing-has-it": "a\U0010FFFDb",
    "long": "This line is far too long to fit on the panel at all",
}
STATUS = {"source": "lyrics", "sources": ["idle", "lyrics"], "afk": {"afk_after": 300, "idle_for": 12.6, "watching": 3}}
CASES += [case(f"text-{name}", ["text", value]) for name, value in TEXTS.items()]
CASES += [
    case("text-two-lines", ["text", "Now playing", "A song title"]),
    case("text-three-lines", ["text", "one", "two", "three"]),
    case("text-four-lines", ["text", "one", "two", "three", "four"]),
    case("text-empty-line", ["text", ""]),
    case("text-centred", ["--align", "center", "text", "Centred", "שלום עולם"]),
    case("text-right", ["text", "--align", "right", "Right", "naïve 12"]),
    case("text-inverted", ["--invert", "text", "Inverted"]),
    case("text-tkl", ["text", "TKL"], on="tkl"),
    case("text-through-the-daemon", ["text", "Hello"], daemon=RUNNING),
    case("text-through-the-daemon-inverted", ["--invert", "--notify", "2.5", "text", "Hi"], daemon=RUNNING),
    case("text-no-keyboard", ["text", "Hello"], on="none"),
] + [case(f"text-size-{size}", ["--size", str(size), "text", "Hello Ay", "日本 สวัสดี"]) for size in (8, 10, 16, 20, 30)]
CASES += [
    case("pipe-lines", ["pipe"], stdin="first\nsecond\nthird\nfourth\nfifth\n"),
    case("pipe-frames", ["pipe", "--mode", "frames"], stdin="a\nb\n\n\nc\nd\ne\nf\n\ng"),
    case("pipe-windows-lines", ["pipe"], stdin="one\r\ntwo\rthree"),
    case("pipe-two-a-frame", ["--lines-per-frame", "2", "pipe"], stdin="1\n2\n3\n"),
    case("pipe-through-the-daemon", ["pipe"], stdin="x\ny\n", daemon=RUNNING),
    case("pipe-nothing", ["pipe"]),
    case("marquee-once", ["marquee", "Hello marquee", "--once", "--step", "40"]),
    case("marquee-until-ctrl-c", ["marquee", "Wraps around", "--step", "60"], interrupt_after=4),
    case("marquee-through-the-daemon", ["marquee", "Slow", "--delay", "0.5", "--step", "50", "--once"], daemon=RUNNING),
    case("watch", ["watch", "date", "--interval", "1"], shell=["line one\nline two\n", "  three\n\nfour\nfive\n"],
         interrupt_after=2),
    case("watch-one-line", ["--lines-per-frame", "1", "watch", "uptime"], shell=["a\nb\n"], interrupt_after=1),
    case("watch-through-the-daemon", ["watch", "true"], shell=[""], daemon=RUNNING, interrupt_after=1),
    case("info", ["info"]),
    case("info-no-keyboard", ["info"], on="none"),
    case("info-daemon", ["info"], daemon=dict(RUNNING, status=STATUS)),
    case("info-daemon-blanked", ["info"], daemon=dict(RUNNING, status=dict(STATUS, blanked=True, blank_reason="afk"))),
    case("info-daemon-pinned", ["info"], daemon=dict(RUNNING, status=dict(STATUS, blanked=True, forced_mode="qwen"))),
    case("info-daemon-no-panel", ["info"], daemon=dict(RUNNING, status={"device_error": "no Apex Pro Gen 3"})),
    case("info-daemon-afk-off", ["info"], daemon=dict(RUNNING, status=dict(STATUS, afk={}))),
    case("info-daemon-afk-blind", ["info"], daemon=dict(RUNNING, status=dict(STATUS, afk={"afk_after": 90}))),
    case("info-daemon-old", ["info"], daemon=dict(RUNNING, status={"source": "idle"})),
]


if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "tests"), exist_ok=True)
    record.save(os.path.join(HERE, "tests", "fixtures.json"), CASES)
    print(f"{len(CASES)} cases")
