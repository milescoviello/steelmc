#!/usr/bin/env python3
"""Record apex_analog.py's keyboard traffic and results into tests/keyboard.json, for the Rust apex-analog to replay
(see hid/record.py). Each case opens the keyboard directly, as the daemon does, against a simulated keyboard that answers
every allowed read from its own state and applies every allowed write. Run it after changing apex_analog.py; CI checks
the file is current."""
import contextlib
import io
import json
import os
import socket
import struct
import sys
import tempfile
import threading
from unittest import mock

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "hid")]

import apex_analog as a  # noqa: E402
import record  # noqa: E402

UNFITTED = {"INT1", "INT2", "INT3", "INT4", "INT5", "#", "ISO\\"}  # an ANSI board: these channels have no switch


class SimKeyboard:
    """Answers like firmware 4.16.8, from state the writes change. drop leaves that many replies unsent; stray sends a
    zeroed report before the next that many replies, as the keyboard's own menu can."""

    def __init__(self, sock, drop=0, stray=0, pressed=None):
        self.sock, self.drop, self.stray = sock, drop, stray
        self.calibration, self.sensor = {}, {}
        for channel, (hid, name, _) in a.CHANNELS.items():
            if name in UNFITTED:
                self.calibration[hid] = a.NO_MAGNET
                self.sensor[channel] = 1500
            else:
                top, rest = 3300 + channel * 3, 860 + channel % 7
                self.calibration[hid] = (top, rest)
                depth = (pressed or {}).get(name, 0)  # 0..255 of the key's range
                self.sensor[channel] = rest + (top - rest) * depth // 255 + (channel % 3)
        self.points = {hid: (50, 46) for hid, _, _ in a.CHANNELS.values()}
        self.modes = {hid: 0 for hid, _, _ in a.CHANNELS.values()}
        self.tenths = {hid: 2 for hid, _, _ in a.CHANNELS.values()}
        self.deep = {hid: (a.DEEP_OFF, a.DEEP_OFF) for hid, _, _ in a.CHANNELS.values()}
        self.bindings = {layer: {} for layer in (0, 1, 2)}
        self.wheel = {0: a.DEFAULT_WHEEL[0], 1: a.DEFAULT_WHEEL[1]}
        self.layer_key, self.layer_lights, self.light_color = 0xF0, {0x42, 0x43, 0x44, 0x45, 0xE3, 0x12}, (255, 32, 0)
        self.rapid_on, self.pairs = False, {i: (0, 0, 0) for i in range(a.RAPID_TAP_PAIRS)}
        self.slot, self.icon, self.colors = 2, 1, []

    def press(self, pressed):
        """Each key in pressed held at that much (0-255) of its range; every other key at rest."""
        for channel, (hid, name, _) in a.CHANNELS.items():
            if name not in UNFITTED:
                top, rest = self.calibration[hid]
                self.sensor[channel] = rest + (top - rest) * pressed.get(name, 0) // 255 + (channel % 3)

    def reply(self, data):
        if self.drop:
            self.drop -= 1
            return
        if self.stray:
            self.stray -= 1
            self.sock.send(bytes(64))
        self.sock.send(bytes(data).ljust(64, b"\0")[:64])

    def binding(self, layer, hid):
        return self.bindings[layer].get(hid, a.default_binding(layer, hid))

    def receive(self, frame):
        frame = bytes(frame)
        assert len(frame) == 65 and frame[0] == 0, frame.hex()
        cmd, p = frame[1], frame[1:]
        if cmd == 0xDA:
            out = b"".join(struct.pack("<BHH", p[2 + 5 * i], *self.calibration.get(p[2 + 5 * i], a.NO_MAGNET)) for i in range(p[1]))
            self.reply(out)
        elif cmd == 0xD7:
            bank = p[1] - 1
            values = [self.sensor.get(bank * a.BANK_SIZE + i, 1500) for i in range(a.BANK_SIZE)]
            self.reply(struct.pack("<28H", *[v + 7 for v in values], *values))
        elif cmd in (0xB1, 0xB2, 0xB4):
            stride = 3 if cmd == 0xB1 else 2
            out = []
            for i in range(p[1]):
                hid = p[2 + stride * i]
                out += [hid, *self.points[hid]] if cmd == 0xB1 else [hid, self.modes[hid] if cmd == 0xB2 else self.tenths[hid]]
            self.reply(bytes(out))
        elif cmd == 0xB3:
            self.reply(bytes(b for i in range(p[2]) for b in (p[3 + 3 * i], *self.deep[p[3 + 3 * i]])))
        elif cmd == 0x9E:
            self.reply(bytes([self.icon]))
        elif cmd == 0xE2:
            self.reply(bytes([self.slot]))
        elif cmd == 0x9A:
            self.reply(bytes([int(self.rapid_on)]))
        elif cmd == 0x9B:
            out = [0x9B, 0, a.RAPID_TAP_PAIRS, 0]
            for i in range(a.RAPID_TAP_PAIRS):
                x, y, mode = self.pairs[i]
                out += [x, y, mode | (0x80 if x else 0), 0, 0, 0]
            self.reply(bytes(out))
        elif cmd == 0xE3:
            self.reply(b"".join(bytes([p[3 + 6 * i]]) + self.binding(p[1], p[3 + 6 * i]) for i in range(p[2])))
        elif cmd == 0xE4:
            self.reply(self.wheel[p[1]][0] + self.wheel[p[1]][1])
        elif cmd == 0xE0:
            self.reply(bytes([self.layer_key]))
        elif cmd == 0xCD:
            mask = bytearray(32)
            for hid in self.layer_lights:
                mask[hid // 8] |= 1 << (hid % 8)
            self.reply(bytes(mask))
        elif cmd == 0xCE:
            self.reply(bytes(self.light_color))
        elif cmd == 0x31:
            for i in range(p[1]):
                self.points[p[2 + 3 * i]] = (p[3 + 3 * i], p[4 + 3 * i])
        elif cmd == 0x32:
            for i in range(p[1]):
                self.modes[p[2 + 2 * i]] = p[3 + 2 * i]
        elif cmd == 0x33:
            for i in range(p[2]):
                self.deep[p[3 + 3 * i]] = (p[4 + 3 * i], p[5 + 3 * i])
        elif cmd == 0x34:
            for i in range(p[1]):
                self.tenths[p[2 + 2 * i]] = p[3 + 2 * i]
        elif cmd == 0x1A:
            self.rapid_on = bool(p[1])
        elif cmd == 0x1B:
            for i in range(p[1]):
                slot, x, y, mode = p[2 + 6 * i:6 + 6 * i]
                self.pairs[slot] = (x, y, mode)
        elif cmd == 0x63:
            for i in range(p[2]):
                self.bindings[p[1]][p[3 + 6 * i]] = bytes(p[4 + 6 * i:9 + 6 * i])
        elif cmd == 0x64:
            self.wheel[p[1]] = (bytes(p[2:7]), bytes(p[7:12]))
        elif cmd == 0x60:
            self.layer_key = p[1]
        elif cmd == 0x4D:
            self.layer_lights = {hid for hid in range(256) if p[1 + hid // 8] >> (hid % 8) & 1}
        elif cmd == 0x4E:
            self.light_color = tuple(p[1:4])
        elif cmd == 0x3A:
            self.colors.append(bytes(p[:2 + 4 * p[1]]))
        elif cmd == 0x3B:
            self.colors.clear()
        elif cmd == a.SAVE_COMMAND:
            self.slot = p[1]
        else:
            raise AssertionError(f"unexpected command {frame[:8].hex(' ')}")


def jsonable(value):
    if isinstance(value, (bytes, bytearray)):
        return bytes(value).hex()
    if isinstance(value, dict):
        return {str(k): jsonable(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [jsonable(v) for v in value]
    if isinstance(value, set):
        return sorted(value)
    return value


def run_calls(kb, calls):
    out = []
    for call in calls:
        name, args = call[0], call[1:]
        args = [a.parse_binding(x[8:]) if isinstance(x, str) and x.startswith("binding:") else x for x in args]
        args = [{k: a.parse_binding(v[8:]) if isinstance(v, str) and v.startswith("binding:") else v for k, v in x.items()}
                if isinstance(x, dict) else x for x in args]
        try:
            result = {"result": jsonable(getattr(kb, name)(*args))}
        except (ValueError, a.ApexError) as e:
            result = {"error": type(e).__name__, "message": str(e)}
        out.append({"call": name, "args": jsonable(call[1:]), **result})
    return out


def case(name, calls, product="1640", firmware="0416", **sim):
    ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    keyboard = SimKeyboard(theirs, **sim)
    tracer = record.Tracer(ours.fileno())

    def write(fd, data):
        keyboard.receive(data)
        return len(data)

    def opened(*_):
        tracer.fd = os.dup(ours.fileno())
        return tracer.fd

    results = []
    try:
        with mock.patch.object(a, "_find_control_node", lambda: ("/dev/fake", firmware, product)), \
                mock.patch.object(a.os, "open", opened), \
                mock.patch.object(a.fcntl, "flock", lambda *_: None), mock.patch("os.write", write), \
                mock.patch("time.sleep", lambda *_: None), tracer.active():
            try:
                kb = a.Keyboard(direct=True)
            except a.ApexError as e:
                return {"name": name, "product": product, "firmware": firmware, "open": {"error": type(e).__name__, "message": str(e)},
                        "calls": [], "trace": tracer.trace}
            open_result = {"result": {"keys": kb.keys, "model": kb.model, "changes": kb.changes}}
            results = run_calls(kb, calls)
            kb.close()
    finally:
        ours.close()
        theirs.close()
    return {"name": name, "product": product, "firmware": firmware, "open": open_result, "calls": results, "trace": tracer.trace}


WASD = "WASD"
ALL_WRITES = [("set_actuation", WASD, 1.5), ("set_mode", WASD, 2), ("set_rapid_distance", WASD, 0.5)]
CASES = [
    case("open", []),
    case("read-untouched", [("read",), ("read", WASD), ("raw", "W")]),
    case("read-pressed", [("read",), ("read", ["SPACE", "LSHIFT"]), ("read", "W,A,SPACE"), ("read", ","), ("raw",)],
         pressed={"W": 255, "A": 128, "S": 3, "D": 40, "SPACE": 200, "LSHIFT": 90, ",": 17}),
    case("read-unknown-key", [("read", "F1"), ("raw", "INT1")]),
    case("channels", [("channels",)]),
    case("actuation", [("actuation",), ("actuation", WASD), ("actuation_icon",), ("active_slot",)]),
    case("set-actuation", [("set_actuation", WASD, 1.5), ("set_actuation", ["LGUI", "W"], 2.0), ("set_actuation", "QE", 0.1),
                           ("set_actuation", "ZX", 4.0), ("set_actuation", "C", 3.65), ("actuation", "WASDQEZXCV"),
                           ("set_actuation", "W", 4.5), ("set_actuation", "W", 0.0)]),
    case("set-actuation-many", [("set_actuation_points", "`1234567890-=QWERTYUIOP[]ASDFGHJKL;'ZXCVBNM,./", 60, 55)]),
    case("modes", [("set_mode", WASD, 2), ("set_mode", "`1234567890-=QWERTYUIOP[]ASDFGHJKL;'ZXCVBNM,./", 0), ("actuation", WASD)]),
    case("rapid-distance", [("rapid_distance",), ("set_rapid_distance", WASD, 0.25), ("set_rapid_distance", "Q", 0.35),
                            ("set_rapid_distance", "E", 4.0), ("set_rapid_distance", "E", 4.1), ("set_rapid_distance", "E", 0.04),
                            ("rapid_distance", "WASDQE")]),
    case("rapid-tap", [("rapid_tap",), ("set_rapid_tap", True, [("A", "D", "last"), ("W", "S", "first"), ("Q", "E", "neither")]),
                       ("rapid_tap",), ("set_rapid_tap", False), ("set_rapid_tap", None, []), ("rapid_tap",),
                       ("set_rapid_tap", None, [("A", "A", "last")]), ("set_rapid_tap", None, [("A", "D", "last")] * 11)]),
    case("deep-actuation", [("deep_actuation", WASD), ("set_deep_actuation", WASD, 3.0), ("set_deep_actuation", ["LGUI", "W"], 2.4),
                            ("set_deep_actuation", "S", None), ("deep_actuation", WASD)]),
    case("bindings", [("bindings", 0, ["CAPS", "F9", "KP1", "WHEEL_PRESS", "W"]), ("bindings", 1, ["F9", "F10", "LGUI", "Q", "CAPS"]),
                      ("bindings", 2, ["W"]), ("bindings", 2, ["F1"]), ("bindings", 3), ("bindings", 0, ["WHEEL_UP"])]),
    case("bindings-all", [("bindings", 0), ("bindings", 2)]),
    case("set-bindings", [("set_bindings", 0, {"CAPS": "binding:esc", "F1": "binding:ctrl+c"}), ("bindings", 0, ["CAPS", "F1"]),
                          ("set_bindings", 1, {"J": "binding:media:mute", "K": "binding:none"}), ("layer_lights",),
                          ("set_bindings", 2, {"W": "binding:mouse4"}), ("set_bindings", 2, {"F1": "binding:esc"})]),
    case("layer", [("layer_lights",), ("layer_light_color",), ("set_layer_light_color", (1, 2, 3)), ("layer_light_color",),
                   ("set_layer_lights", {0x04, 0x05, 0xFF}), ("layer_lights",), ("layer_key",), ("set_layer_key", "caps"),
                   ("layer_key",), ("set_layer_key", "F13")]),
    case("wheel", [("wheel", 0), ("wheel", 1), ("set_wheel", 0, "binding:media:next", "binding:media:previous"), ("wheel", 0),
                   ("wheel", 2)]),
    case("colors", [("set_colors", {"W": (255, 0, 0), "ESC": (1, 2, 3), "KP1": (4, 5, 6), "space": (7, 8, 9)}),
                    ("set_all_colors", 10, 20, 30), ("clear_colors",), ("set_colors", {"NOPE": (1, 1, 1)})]),
    case("save", [("save_to_keyboard", 3), ("active_slot",), ("save_to_keyboard", 6)]),
    case("lost-replies", [("actuation_icon",), ("read", "W")], drop=3),
    case("stray-reports", [("read", WASD), ("actuation", "W")], stray=2),
    case("experimental-model", ALL_WRITES + [("actuation", WASD)], product="1610"),
    case("other-firmware", [], firmware="0417"),
]

# ---- the command line --------------------------------------------------------------------------------------------

PROGRAM = "/usr/bin/apex-analog"  # where shutil.which finds it, for autostart
real_write = os.write


def read_tree(root):
    out = {}
    for folder, _, files in os.walk(root):
        for name in sorted(files):
            path = os.path.join(folder, name)
            if not os.path.isfile(path):  # a socket, say
                continue
            with open(path) as f:
                out[os.path.relpath(path, root)] = f.read()
    return dict(sorted(out.items()))


class Clock:
    """time.monotonic for a recording: set by the scripted stream for each frame, or moving on by step at every call a
    command makes itself. The keyboard's own reply timeouts see the clock stand still, as they run on their own timer."""

    def __init__(self, step=0.0):
        self.now, self.step = 0.0, step

    def __call__(self):
        t = self.now
        if sys._getframe(1).f_code.co_name.startswith("cmd_"):
            self.now += self.step
        return t


class ScriptedKeyEvents:
    """KeyEvents with the presses of keys that have no sensor scripted, one list per call."""

    def __init__(self, script):
        self.script = list(script)

    def presses(self, now):
        return self.script.pop(0) if self.script else []

    def close(self):
        pass


class ScriptedAudio:
    """AudioMeter with fixed levels."""

    def __init__(self, levels):
        self.levels = list(levels)

    def start(self):
        pass

    def close(self):
        pass


class ScriptedStats:
    """SystemStats with each reading scripted, one value per call."""

    def __init__(self, script):
        self.script = {name: list(values) for name, values in script.items()}

    def __getattr__(self, name):
        values = self.script.get(name, [0.0])
        return lambda: values.pop(0) if len(values) > 1 else values[0]


class OleddStandIn:
    """apex-oledd's socket: takes each message and answers it, keeping what it got."""

    def __init__(self, path):
        self.messages = []
        self.server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.server.bind(path)
        self.server.listen(4)
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self):
        while True:
            try:
                connection, _ = self.server.accept()
            except OSError:
                return
            with connection:
                line = connection.makefile().readline()
                if line:
                    self.messages.append(json.loads(line))
                    connection.sendall(b'{"ok": true}\n')

    def close(self):
        self.server.close()


DEVICES = []  # what the case's virtual devices, key grab, MIDI port and commands did, in order
GRAB_KEYS = [1, 2, 3, 4, 5, 15, 16, 17, 18, 19, 30, 31, 32, 42, 57, 119]  # the key codes the stand-in keyboard has
GRAB_DENIED = PermissionError(13, "Permission denied", "/dev/input/event3")


class FakeUinput:
    """_Uinput, keeping what each virtual device was made with and sent."""
    made = 0

    def __init__(self, name, ids, keys=(), rels=(), abses=None):
        FakeUinput.made += 1
        self.name, self.path = name, f"/dev/input/virtual{FakeUinput.made}"
        DEVICES.append(["create", name, list(ids), list(keys), list(rels), [[c, lo, hi] for c, (lo, hi) in (abses or {}).items()]])

    def emit(self, kind, code, value):
        DEVICES.append(["emit", self.name, kind, code, value])

    def sync(self):
        self.emit(a.EV_SYN, 0, 0)

    def close(self):
        DEVICES.append(["destroy", self.name])


class FakeSwallow:
    """Swallow, keeping what it was asked to hold back, without touching an input device. refuse is raised instead, for
    a case with no access to them."""
    refuse = None

    def __init__(self, blocked, output, pause_code=None, nodes=None):
        if FakeSwallow.refuse:
            raise FakeSwallow.refuse
        self.blocked, self.output, self.pause_code, self.paused, self.fds = set(blocked), output, pause_code, False, []
        DEVICES.append(["hold", sorted(blocked), pause_code])

    def capabilities(self):
        return set(GRAB_KEYS)

    def grab(self, wait=3.0):
        DEVICES.append(["grab"])
        return True

    def stop(self):
        DEVICES.append(["let go"])


class FakeMidi:
    """AlsaMidi, keeping every event sent."""
    address = "128:0"

    def __init__(self, name="Apex Analog"):
        DEVICES.append(["midi", name])

    def __getattr__(self, kind):
        return lambda *values: DEVICES.append([kind, *values])

    def note_off(self, channel, note, velocity=64):
        DEVICES.append(["note_off", channel, note, velocity])

    def close(self):
        DEVICES.append(["midi closed"])


class FakePopen:
    """subprocess.Popen for the commands rules run: kept, never run, and finished at once."""

    def __init__(self, command, **_):
        DEVICES.append(["run", command])

    def poll(self):
        return 0


def play_now(mapper, name):
    """Mapper._play without its thread, so the recording has every macro keystroke in order."""
    if mapper.virtual_keys:
        a.play_macro(mapper.virtual_keys, mapper.macros[name])


def cli(name, argv, input=None, files=None, setup=None, loose=False, product="1640", frames=None, hz=60, clock_step=0.0,
        key_presses=(), stdin="", audio=None, stats=None, packets=None, title="", oledd=False, grab_denied=False,
        recorded=None, **sim):
    """One command line, run by apex_analog.main against the simulated keyboard with no daemon, in an empty home: what it
    sent, printed and returned, and the files it left. files are written there first; setup changes the keyboard's
    state first. loose cases are argparse's own text, compared by status only. grab_denied refuses access to the
    keyboard's input devices; recorded is what macro record hears."""
    ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    keyboard = SimKeyboard(theirs, **sim)
    if setup:
        setup(keyboard)
    tracer = record.Tracer(ours.fileno())
    real_access, real_open = os.access, os.open
    clock = Clock(clock_step)

    def scripted(self, rate=100, keys=None):
        dynamic = callable(keys)
        names = None if dynamic else a.key_names(keys)
        for i, frame in enumerate(frames or []):
            if not clock_step:
                clock.now = i / rate
            keyboard.press(frame)
            yield self.read(a.key_names(keys()) if dynamic else names)
        raise KeyboardInterrupt

    def write(fd, data):
        if fd != tracer.fd:
            return real_write(fd, data)
        keyboard.receive(data)
        return len(data)

    def opened(path, *rest):
        if path != "/dev/fake":
            return real_open(path, *rest)
        tracer.fd = os.dup(ours.fileno())
        return tracer.fd

    packet_script = list(packets or [])

    def receive(self, now):
        for packet in (packet_script.pop(0) if packet_script else []):
            self.latest, self.received = tuple(packet), now

    def rev_start(self, kb):
        a.Effect.start(self, kb)

    def auto_start(self, kb):
        self.current, self.done = None, False
        self.window = self.title()

    DEVICES.clear()
    FakeUinput.made = 0
    FakeSwallow.refuse = GRAB_DENIED if grab_denied else None
    with tempfile.TemporaryDirectory() as home:
        os.makedirs(os.path.join(home, "run"))
        stand_in = OleddStandIn(os.path.join(home, "run", "apex-oledd.sock")) if oledd else None
        for relpath, content in (files or {}).items():
            os.makedirs(os.path.dirname(os.path.join(home, relpath)), exist_ok=True)
            with open(os.path.join(home, relpath), "w") as f:
                f.write(content)
        env = {"XDG_CONFIG_HOME": os.path.join(home, "config"), "XDG_STATE_HOME": os.path.join(home, "state"),
               "XDG_RUNTIME_DIR": os.path.join(home, "run")}
        try:
            with contextlib.ExitStack() as patches:
                patches.enter_context(mock.patch.dict(os.environ, env))
                patches.enter_context(mock.patch.object(a, "_find_control_node", lambda: ("/dev/fake", "0416", product)))
                patches.enter_context(mock.patch.object(a.os, "open", opened))
                patches.enter_context(mock.patch.object(a.fcntl, "flock", lambda *_: None))
                patches.enter_context(mock.patch("os.write", write))
                patches.enter_context(mock.patch("time.sleep", lambda *_: None))
                patches.enter_context(mock.patch.object(a, "daemon_client", lambda start=True: None))
                patches.enter_context(mock.patch.object(a, "_physical_key_nodes", lambda: []))
                patches.enter_context(mock.patch.object(a.shutil, "which", lambda name: PROGRAM if name == "apex-analog" else None))
                patches.enter_context(mock.patch("os.access", lambda path, mode: path == "/dev/uinput" or real_access(path, mode)))
                patches.enter_context(mock.patch.object(a.Keyboard, "stream", scripted))
                patches.enter_context(mock.patch("time.monotonic", clock))
                patches.enter_context(mock.patch.object(a, "KeyEvents", lambda *_: ScriptedKeyEvents(key_presses)))
                patches.enter_context(mock.patch.object(a.sys, "stdin", io.StringIO(stdin)))
                patches.enter_context(mock.patch.object(a, "AudioMeter", lambda: ScriptedAudio(audio or [0.0] * 14)))
                patches.enter_context(mock.patch.object(a, "SystemStats", lambda: ScriptedStats(stats or {})))
                patches.enter_context(mock.patch.object(a.RevLights, "receive", receive))
                patches.enter_context(mock.patch.object(a.RevLights, "start", rev_start))
                patches.enter_context(mock.patch.object(a.AutoProfiles, "start", auto_start))
                patches.enter_context(mock.patch.object(a, "_window_title", lambda: title))
                patches.enter_context(mock.patch.object(a, "_Uinput", FakeUinput))
                patches.enter_context(mock.patch.object(a, "Swallow", FakeSwallow))
                patches.enter_context(mock.patch.object(a, "AlsaMidi", FakeMidi))
                patches.enter_context(mock.patch.object(a.subprocess, "Popen", FakePopen))
                patches.enter_context(mock.patch.object(a.Mapper, "_play", play_now))
                if recorded is not None:
                    patches.enter_context(mock.patch.object(a, "_record_macro", lambda: [list(e) for e in recorded]))
                result = record.run(name, argv, lambda: a.main(argv), tracer, input=input)
            result["files"] = files or {}
            result["after"] = read_tree(home)
            for stream in ("stdout", "stderr"):  # the home folder differs on every run
                result[stream] = result[stream].replace(home, "$HOME")
            result["product"] = product
            result.update(frames=len(frames or []), hz=hz, clock_step=clock_step, key_presses=list(key_presses), stdin=stdin,
                          audio=audio or [0.0] * 14, stats=stats or {}, packets=packets or [], title=title,
                          oledd=stand_in.messages if stand_in else None, devices=list(DEVICES),
                          grab_error=str(GRAB_DENIED) if grab_denied else None, recorded=recorded)
            if stand_in:
                stand_in.close()
        finally:
            ours.close()
            theirs.close()
    if loose:
        result["stdout"] = ""
        result["loose"] = True
    return result


def changed_bindings(kb):
    kb.bindings[0][0x39] = a.parse_binding("esc")
    kb.bindings[1][0x0D] = a.parse_binding("media:mute")
    kb.wheel[0] = (a.parse_binding("media:next"), a.DEFAULT_WHEEL[0][1])
    kb.layer_key = 0x39


def changed_keys(kb):
    changed_bindings(kb)
    kb.layer_key = 0xF0
    kb.bindings[2][0x39] = a.parse_binding("ctrl")


def rapid_keys(kb):
    for name in "WASD":
        kb.modes[a.BY_NAME[name][1]] = a.RAPID_TRIGGER_MODE
    kb.tenths[a.BY_NAME["W"][1]] = 4
    kb.deep[a.BY_NAME["Q"][1]] = (84, 77)
    kb.rapid_on, kb.pairs[0] = True, (0x04, 0x07, 0)


TYPING = [{}, {"W": 40}, {"W": 160}, {"W": 255}, {"W": 120, "A": 30}, {"W": 10, "A": 200}, {"A": 255, "SPACE": 90},
          {"A": 20, "SPACE": 230}, {"SPACE": 255}, {"SPACE": 40}, {}, {"J": 255}, {"J": 3}, {}]
PROFILE = json.dumps({"keys": {"W": {"count": 40, "bins": [0] * 20 + [5, 10, 15, 5] + [0] * 13 + [3, 2, 0, 0], "speed": 4000.5,
                                     "held": 3.25, "near_misses": 2},
                               "A": {"count": 10, "bins": [0] * 8 + [4] + [0] * 31 + [6], "speed": 900.0, "held": 1.0,
                                     "near_misses": 4}},
                      "other": {"ESC": 7, "F5": 2}})
LONG = [{"W": (i * 37) % 256, "A": (i * 91) % 256} for i in range(25)]
AUTO = json.dumps({"rules": [{"window": "BeamNG", "preset": "gaming", "lights": "ripple"},
                             {"window": "Firefox", "lights": "glow-keep"}, {"window": "Stats", "lights": "stats"}],
                   "default": {"preset": "typing", "lights": "off"}})
AUTO_PRESETS = '{"gaming": {"W": [21, 18, 2], "A": [21, 18, 2]}}'
REVS = [[], [[3, 3000.0, False]], [[3, 4500.0, False], [3, 5200.0, False]], [], [[4, 6800.0, False]], [[4, 7000.0, True]],
        [[0, 1500.0, False]], [[1, 900.0, False]]] + [[]] * 17
MORE_CASES = [
    cli("lights-music", ["lights", "--watch", "--effect", "music"], frames=TYPING,
        audio=[0.0, 0.1, 0.3, 0.5, 0.7, 0.9, 1.0, 0.8, 0.6, 0.4, 0.2, 0.05, 0.01, 0.0]),
    cli("lights-music-keep", ["lights", "--watch", "--effect", "music", "--keep"], frames=TYPING, audio=[0.6] * 14),
    cli("lights-stats", ["lights", "--watch", "--effect", "stats", "--stats", "cpu,ram,temp", "--hz", "10"], frames=LONG, hz=10,
        stats={"cpu": [0.0, 0.25, 0.75], "ram": [0.5], "temp": [0.33, 0.9]}),
    cli("lights-stats-bad", ["lights", "--watch", "--effect", "stats", "--stats", "cpu,fans"], frames=TYPING),
    cli("lights-rev", ["lights", "--watch", "--effect", "rev", "--redline", "7000", "--hz", "10"], frames=LONG, hz=10, packets=REVS),
    cli("lights-rev-learns", ["lights", "--watch", "--effect", "rev", "--hz", "10"], frames=LONG, hz=10, packets=REVS),
    cli("lights-heatmap", ["lights", "--watch", "--effect", "heatmap"], frames=TYPING, key_presses=[[], ["ESC"]],
        files={"state/apex-analog/typing-profile.json": PROFILE}),
    cli("lights-heatmap-none", ["lights", "--watch", "--effect", "heatmap"], frames=TYPING),
    cli("lights-detach-no-daemon", ["lights", "--effect", "ripple"]),
    cli("stream-udp-needs-keys", ["stream", "--watch", "--udp", "127.0.0.1:9"], frames=TYPING),
    cli("stream-udp-all-remote", ["stream", "--watch", "--udp", "10.0.0.1:9", "--keys", "all"], frames=TYPING),
    cli("stream-udp-bad-target", ["stream", "--watch", "--udp", "nowhere", "--keys", "W"], frames=TYPING),
    cli("stream-udp", ["stream", "--watch", "--udp", "127.0.0.1:9", "--keys", "WASD"], frames=TYPING),
    cli("stream-osc-events", ["stream", "--watch", "--osc", "127.0.0.1:9", "--keys", "all", "--events"], frames=TYPING, hz=200),
    cli("stream-serve", ["stream", "--watch", "--serve", "0", "--keys", "W"], frames=TYPING),
    cli("stream-detach-no-daemon", ["stream", "--udp", "127.0.0.1:9", "--keys", "W"]),
    cli("overlay", ["overlay", "--watch", "--port", "0"], frames=TYPING),
    cli("overlay-all", ["overlay", "--watch", "--port", "0", "--keys", "all"], frames=TYPING),
    cli("oled-not-running", ["oled", "--watch"], frames=TYPING),
    cli("oled", ["oled", "--watch"], frames=TYPING, hz=30, oledd=True),
    cli("oled-map", ["oled", "--watch", "--map", "--hz", "10"], frames=TYPING, hz=10, oledd=True),
    cli("auto-no-rules", ["auto", "--watch"]),
    cli("auto-example", ["auto", "--example"]),
    cli("auto-beamng", ["auto", "--watch"], frames=TYPING, title="BeamNG.drive 0.40",
        files={"config/apex-analog/auto.json": AUTO, "config/apex-analog/presets.json": AUTO_PRESETS}),
    cli("auto-firefox", ["auto", "--watch"], frames=TYPING, title="Mozilla Firefox",
        files={"config/apex-analog/auto.json": AUTO, "config/apex-analog/presets.json": AUTO_PRESETS}),
    cli("auto-default", ["auto", "--watch"], frames=TYPING, title="Terminal",
        files={"config/apex-analog/auto.json": AUTO, "config/apex-analog/presets.json": AUTO_PRESETS}),
    cli("auto-stats", ["auto", "--watch", "--hz", "10"], frames=LONG, hz=10, title="Stats", stats={"cpu": [0.0, 0.5], "ram": [0.25]},
        files={"config/apex-analog/auto.json": AUTO}),
    cli("magnet-no-terminal", ["magnet"]),
    cli("typeprint-forget", ["typeprint", "forget"], files={"config/apex-analog/typeprint.json": '{"limit": 1.0}'}),
    cli("typeprint-check-nothing", ["typeprint", "check"]),
    cli("typeprint-enroll-no-terminal", ["typeprint", "enroll"]),
]

LIVE_CASES = [
    cli("bars-no-terminal", ["bars"]),
    cli("stream", ["stream"], frames=TYPING),
    cli("stream-keys", ["stream", "--keys", "WASD", "--hz", "30"], frames=TYPING, hz=30),
    cli("stream-all", ["stream", "--keys", "all"], frames=TYPING),
    cli("stream-events", ["stream", "--events"], frames=TYPING, hz=200),
    cli("stream-events-levels", ["stream", "--events", "--down", "1.0", "--up", "0.1", "--keys", "W,A"], frames=TYPING, hz=200),
    cli("lights-watch", ["lights", "--watch"], frames=TYPING),
    cli("lights-keep", ["lights", "--watch", "--keep"], frames=TYPING),
    cli("lights-colors", ["lights", "--watch", "--color", "00ff80", "--base", "101010", "--fade", "0.5"], frames=TYPING),
    cli("lights-no-fade", ["lights", "--watch", "--fade", "0"], frames=TYPING),
    cli("lights-keys", ["lights", "--watch", "--keys", "WS"], frames=TYPING),
    cli("lights-ripple", ["lights", "--watch", "--effect", "ripple"], frames=TYPING),
    cli("lights-ripple-keep", ["lights", "--watch", "--effect", "ripple", "--keep", "--color", "ff0000"], frames=TYPING),
    cli("lights-off", ["lights", "--off"]),
    cli("lights-bad-color", ["lights", "--watch", "--color", "red"], frames=TYPING),
    cli("paint", ["paint"], stdin='{"W": "FF0000", "ESC": [0, 255, 0]}\n\n{"all": "000010"}\n{"clear": true, "A": "#00ff00"}\n'),
    cli("paint-stay", ["paint", "--stay"], stdin='{"W": "FF0000"}\n'),
    cli("paint-bad-color", ["paint"], stdin='{"W": [1, 2]}\n'),
    cli("record", ["record"], frames=TYPING, key_presses=[[], ["ESC"], [], ["F5", "ESC"]]),
    cli("record-onto-profile", ["record"], frames=TYPING, files={"state/apex-analog/typing-profile.json": PROFILE}),
    cli("profile-none", ["profile"]),
    cli("profile", ["profile"], files={"state/apex-analog/typing-profile.json": PROFILE}),
    cli("profile-low-actuation", ["profile"], files={"state/apex-analog/typing-profile.json": PROFILE},
        setup=lambda kb: kb.points.update({hid: (5, 5) for hid in kb.points})),
    cli("profile-off-no-daemon", ["profile", "--off"]),
    cli("health", ["health"], clock_step=0.5),
    cli("health-all", ["health", "--all"], clock_step=0.7, pressed={"W": 40}),
    *MORE_CASES,
]

TOGGLE = [{}, {"SS": 255}, {"SS": 255, "J": 255}, {"SS": 255}, {"W": 200}, {}, {"SS": 255, "J": 255}, {"W": 200}, {}]
TAPPED = [{}, {"SS": 255}, {}, {"SS": 255}, {"SS": 255, "J": 255}, {"SS": 255}, {}, {"J": 255}, {"J": 255, "SS": 255},
          {"SS": 255}, {"SS": 255, "J": 200}, {}, {"SS": 255}] + [{"SS": 255}] * 25 + [{}]
MOUSE = [{}, {"J": 255}, {"J": 255, "I": 128}, {"L": 60}, {"U": 255}, {"H": 255}, {"H": 255, ";": 255}, {";": 30}, {}]
OUTPUTS = [{}, {"W": 255}, {"W": 255}, {"W": 255}, {"W": 60}, {}, {"SPACE": 255}, {"SPACE": 255}, {}, {"J": 255}, {"J": 255},
           {}, {"J": 255}, {}]
LEVERS = [{}, {"W": 128}, {"W": 255, "A": 200}, {"D": 255}, {"A": 100, "D": 100}, {"SPACE": 255}, {}]
PIANO = [{}, {"Z": 60}, {"Z": 255}, {"Z": 255, "X": 120}, {"Z": 20, "X": 255}, {"TAB": 200}, {"CAPS": 255}, {"LSHIFT": 128},
         {"F": 255, "Z": 200}, {}]
TYPED = [{}, {"W": 60}, {"W": 255}, {"W": 20}, {}, {"A": 60}, {"A": 60, "S": 60}, {"S": 60}, {"S": 30}, {}, {"J": 255}, {},
         {"LSHIFT": 200, "K": 60}, {"LSHIFT": 200}, {}] + [{"L": 60}] * 12 + [{}]
MACROS = '{"hello": [{"text": "Hi!"}, 50.0, "LCTRL+C"], "held": [{"events": [[29, 1, 0], [46, 1, 20]]}]}'
SHORTCUTS = '{"J": "key:F13", "SS": "run:true"}'
MODE_CASES = [
    cli("gamepad", ["gamepad", "--watch"], frames=TYPING, hz=120),
    cli("gamepad-detach-no-daemon", ["gamepad"]),
    cli("map-two-players", ["map", "--watch", "W=lt", "A=lx-", "J=a", "SPACE=dpad-up", "S=p2:rt", "D=p2:ly+"], frames=TYPING,
        hz=120),
    cli("map-stick2", ["map", "--watch", "stick2", "--curve", "1.5", "--deadzone", "0.5"], frames=LONG, hz=120),
    cli("map-mouse", ["map", "--watch", "mouse", "--mouse-speed", "600"], frames=MOUSE, hz=120),
    cli("map-outputs", ["map", "--watch", "W=tap:RIGHT", "SPACE=run:echo hi", "J=volume+", "A=key:F13@2.0"], frames=OUTPUTS,
        hz=120),
    cli("map-rapid", ["map", "--watch", "W=key:F14", "--rapid", "0.3"], frames=LONG, hz=120),
    cli("map-levers", ["map", "--watch", "W=clutch", "LSHIFT=handbrake", "A=axis:1+", "D=axis:1-", "SPACE=axis:9", "S=axis:2"],
        frames=LEVERS, hz=120),
    cli("map-macro", ["map", "--watch", "J=macro:hello", "W=macro:held@3.0"], frames=OUTPUTS, hz=120,
        files={"config/apex-analog/macros.json": MACROS}),
    cli("map-macro-missing", ["map", "--watch", "J=macro:nope", "W=rt"], frames=OUTPUTS, hz=120),
    cli("map-chords", ["map", "--watch", "SS+J=key:F13", "SS+W=run:notify-send hi", "A=rt"], frames=TAPPED, hz=120),
    cli("map-toggle", ["map", "--watch", "W=rt", "--toggle", "J", "--toggle-colors", "0000ff"], frames=TOGGLE, hz=120),
    cli("map-toggle-taken", ["map", "--watch", "W=rt", "--toggle", "Q"], frames=TOGGLE, hz=120),
    cli("map-lights", ["map", "--watch", "W=rt", "--lights", "--keep"], frames=TYPING, hz=120),
    cli("map-no-swallow", ["map", "--watch", "W=rt", "--no-swallow", "--pause-key", ""], frames=TYPING, hz=120),
    cli("map-grab-denied", ["map", "--watch", "W=key:F13"], frames=TYPING, hz=120, grab_denied=True),
    cli("map-all-keys", ["map", "--watch", "W=rt", "--keys", "all"], frames=TYPING, hz=120),
    cli("map-network-needs-keys", ["map", "--watch", "W=rt", "--udp", "127.0.0.1:9"], frames=TYPING, hz=120),
    cli("map-udp", ["map", "--watch", "W=rt", "--udp", "127.0.0.1:9", "--keys", "W,A"], frames=TYPING, hz=120),
    cli("map-nothing", ["map", "--watch"], frames=TYPING, hz=120),
    cli("map-bad-output", ["map", "--watch", "W=nonsense"], frames=TYPING, hz=120),
    cli("map-bad-rule", ["map", "--watch", "W"], frames=TYPING, hz=120),
    cli("map-bad-depth", ["map", "--watch", "J=key:F13@deep"], frames=TYPING, hz=120),
    cli("map-p2-mouse", ["map", "--watch", "J=p2:mouse-left"], frames=TYPING, hz=120),
    cli("map-ss-tap-stick", ["map", "--watch", "SS=lx-"], frames=TYPING, hz=120),
    cli("map-ss-taken", ["map", "--watch", "SS+T=key:F13"], frames=TYPING, hz=120),
    cli("map-axis-both", ["map", "--watch", "W=axis:1", "A=axis:1+"], frames=TYPING, hz=120),
    cli("map-axis-too-far", ["map", "--watch", "W=axis:65"], frames=TYPING, hz=120),
    cli("map-full", ["map", "--watch", "W=rt", "--full", "0.2"], frames=TYPING, hz=120),
    cli("map-bad-pause-key", ["map", "--watch", "W=rt", "--pause-key", "NOPE"], frames=TYPING, hz=120),
    cli("map-unfitted", ["map", "--watch", "INT1=rt"], frames=TYPING, hz=120),
    cli("shortcut-list-none", ["shortcut", "list"]),
    cli("shortcut-list", ["shortcut", "list"], files={"config/apex-analog/shortcuts.json": SHORTCUTS}),
    cli("shortcut-list-json", ["shortcut", "list", "--json"], files={"config/apex-analog/shortcuts.json": SHORTCUTS}),
    cli("shortcut-add", ["shortcut", "add", "j", "volume+"], files={"config/apex-analog/shortcuts.json": SHORTCUTS}),
    cli("shortcut-add-tap", ["shortcut", "add", "SS", "key:F13"]),
    cli("shortcut-add-taken", ["shortcut", "add", "Q", "key:F13"]),
    cli("shortcut-add-bad", ["shortcut", "add", "J", "lx-"]),
    cli("shortcut-add-no-output", ["shortcut", "add", "J"]),
    cli("shortcut-no-key", ["shortcut", "remove"]),
    cli("shortcut-remove", ["shortcut", "remove", "J"], files={"config/apex-analog/shortcuts.json": SHORTCUTS}),
    cli("shortcuts-none", ["shortcuts", "--watch"]),
    cli("shortcuts", ["shortcuts", "--watch"], frames=TAPPED, hz=120, files={"config/apex-analog/shortcuts.json": SHORTCUTS}),
    cli("midi", ["midi", "--watch"], frames=TYPING, hz=300),
    cli("midi-piano", ["midi", "--watch", "--no-swallow"], frames=PIANO, hz=300),
    cli("midi-grid", ["midi", "--watch", "--layout", "grid", "--aftertouch", "channel", "--cc", "F=74", "--channel", "2",
                      "--octave", "-1"], frames=PIANO, hz=300),
    cli("midi-lights", ["midi", "--watch", "--aftertouch", "off", "--lights", "--soft", "4", "--hard", "80"], frames=PIANO,
        hz=300),
    cli("midi-channel", ["midi", "--watch", "--channel", "17"], frames=PIANO, hz=300),
    cli("midi-bad-cc", ["midi", "--watch", "--cc", "F"], frames=PIANO, hz=300),
    cli("midi-cc-not-a-number", ["midi", "--watch", "--cc", "F=x"], frames=PIANO, hz=300),
    cli("type", ["type", "--watch"], frames=TYPED, hz=300),
    cli("type-combo", ["type", "--watch", "--combo", "J=LCTRL+J", "--combo", ";=F13", "--hold", "0.02"], frames=TYPED, hz=300),
    cli("type-deep", ["type", "--watch", "--deep", "1.0"], frames=TYPED, hz=300),
    cli("type-bad-combo", ["type", "--watch", "--combo", "J=NOPE"], frames=TYPED, hz=300),
    cli("macro-list-none", ["macro", "list"]),
    cli("macro-list", ["macro", "list"], files={"config/apex-analog/macros.json": MACROS}),
    cli("macro-add", ["macro", "add", "copy", "text:Hi there!", "100", "1.5", "LCTRL+C"],
        files={"config/apex-analog/macros.json": MACROS}),
    cli("macro-add-bad", ["macro", "add", "copy", "NOPE+C"]),
    cli("macro-add-nothing", ["macro", "add", "copy"]),
    cli("macro-no-name", ["macro", "run"]),
    cli("macro-delete", ["macro", "delete", "hello"], files={"config/apex-analog/macros.json": MACROS}),
    cli("macro-delete-missing", ["macro", "delete", "nope"], files={"config/apex-analog/macros.json": MACROS}),
    cli("macro-run", ["macro", "run", "hello"], files={"config/apex-analog/macros.json": MACROS}),
    cli("macro-run-held", ["macro", "run", "held"], files={"config/apex-analog/macros.json": MACROS}),
    cli("macro-record-no-keyboard", ["macro", "record", "mine"]),
    cli("macro-record", ["macro", "record", "mine"], recorded=[[30, 1, 0], [30, 0, 85], [48, 1, 120], [48, 0, 60]]),
]

PRESETS = '{"fast": {"W": [21, 18, 2], "A": [21, 18, 2], "LGUI": [60, 55, 0], "INT1": [50, 46, 0]}}'
CLI_CASES = [
    cli("help", ["help"]),
    cli("help-topic", ["help", "bind"], loose=True),
    cli("help-unknown", ["help", "nope"]),
    cli("version", ["--version"]),
    cli("status-no-daemon", ["status"]),
    cli("off-no-daemon", ["off", "lights"]),
    cli("stop-no-daemon", ["stop"]),
    cli("autostart-status-off", ["autostart", "status"]),
    cli("autostart-on", ["autostart", "on"]),
    cli("autostart-on-lights", ["autostart", "on", "lights", "--effect", "ripple"]),
    cli("autostart-status-on", ["autostart", "status"],
        files={"config/autostart/apex-analog.desktop": "[Desktop Entry]\nExec=/usr/bin/apex-analog daemon\n"}),
    cli("autostart-off", ["autostart", "off"],
        files={"config/autostart/apex-analog.desktop": "[Desktop Entry]\nExec=/usr/bin/apex-analog daemon\n"}),
    cli("info", ["info"]),
    cli("info-json", ["info", "--json"], setup=rapid_keys),
    cli("info-rapid", ["info"], setup=rapid_keys, pressed={"W": 200}),
    cli("info-experimental", ["info"], product="1610"),
    cli("save-experimental", ["save", "--yes"], product="1614"),
    cli("actuation", ["actuation"], setup=rapid_keys),
    cli("actuation-set", ["actuation", "W", "1.5"]),
    cli("actuation-set-lgui", ["actuation", "W,LGUI", "2"]),
    cli("actuation-set-all", ["actuation", "all", "1.0"]),
    cli("actuation-no-depth", ["actuation", "W"]),
    cli("actuation-unfitted", ["actuation", "INT1", "1.0"]),
    cli("actuation-out-of-range", ["actuation", "W", "9"]),
    cli("actuation-deep", ["actuation", "WASD", "3.0", "--deep"]),
    cli("actuation-deep-shallow", ["actuation", "W", "0.4", "--deep"]),
    cli("actuation-deep-off", ["actuation", "Q,LGUI", "0", "--deep"], setup=rapid_keys),
    cli("rapid", ["rapid"], setup=rapid_keys),
    cli("rapid-none", ["rapid"]),
    cli("rapid-json", ["rapid", "--json"], setup=rapid_keys),
    cli("rapid-on", ["rapid", "WASD", "on", "--distance", "0.4"]),
    cli("rapid-off-all", ["rapid", "all", "off"], setup=rapid_keys),
    cli("rapid-distance-only", ["rapid", "W", "--distance", "0.25"]),
    cli("rapid-no-state", ["rapid", "W"]),
    cli("rapid-tap", ["rapid-tap"], setup=rapid_keys),
    cli("rapid-tap-json", ["rapid-tap", "--json"], setup=rapid_keys),
    cli("rapid-tap-on-default", ["rapid-tap", "on"]),
    cli("rapid-tap-on-pairs", ["rapid-tap", "on", "A/D", "W/S:first", "Q/E:neither"]),
    cli("rapid-tap-off", ["rapid-tap", "off"], setup=rapid_keys),
    cli("rapid-tap-pairs-only", ["rapid-tap", "A/D"]),
    cli("rapid-tap-bad-pair", ["rapid-tap", "on", "A-D"]),
    cli("bindings", ["bindings"]),
    cli("bindings-changed", ["bindings"], setup=changed_bindings),
    cli("bindings-full-ss", ["bindings", "--full", "--layer", "ss"]),
    cli("bindings-json", ["bindings", "--json", "--layer", "base"], setup=changed_bindings),
    cli("bind", ["bind", "caps", "esc"]),
    cli("bind-default", ["bind", "CAPS", "default"], setup=changed_bindings),
    cli("bind-wheel", ["bind", "WHEEL_UP", "media:next"]),
    cli("bind-wheel-deep", ["bind", "WHEEL_UP", "esc", "--layer", "deep"]),
    cli("bind-deep-no-sensor", ["bind", "F1", "esc", "--layer", "deep"]),
    cli("bind-deep", ["bind", "J", "mouse4", "--layer", "deep"]),
    cli("bind-layer-key", ["bind", "SS", "esc"]),
    cli("bind-ss", ["bind", "J", "media:mute", "--layer", "ss"]),
    cli("bind-unknown-action", ["bind", "J", "nope"]),
    cli("unbind-nothing", ["unbind", "CAPS"]),
    cli("unbind-changed", ["unbind", "CAPS"], setup=changed_bindings),
    cli("unbind-layer", ["unbind", "J", "--layer", "ss"], setup=changed_bindings),
    cli("unbind-every-layer", ["unbind", "CAPS"], setup=changed_keys),
    cli("unbind-wheel", ["unbind", "WHEEL_UP"], setup=changed_keys),
    cli("bindings-deep", ["bindings", "--layer", "deep"], setup=changed_keys),
    cli("ss-lights", ["ss-lights"]),
    cli("ss-lights-sync", ["ss-lights", "sync"], setup=changed_bindings),
    cli("ss-lights-color", ["ss-lights", "--color", "#00ffff"]),
    cli("ss-lights-bad-color", ["ss-lights", "--color", "teal"]),
    cli("layer-key", ["layer-key"], setup=changed_bindings),
    cli("layer-key-set", ["layer-key", "CAPS"]),
    cli("layer-key-back", ["layer-key", "SS"], setup=changed_bindings),
    cli("layer-key-wheel", ["layer-key", "WHEEL_PRESS"]),
    cli("preset-list-none", ["preset", "list"]),
    cli("preset-list", ["preset", "list"], files={"config/apex-analog/presets.json": PRESETS}),
    cli("preset-save", ["preset", "save", "mine"], setup=rapid_keys),
    cli("preset-use", ["preset", "use", "fast"], files={"config/apex-analog/presets.json": PRESETS}),
    cli("preset-use-missing", ["preset", "use", "slow"], files={"config/apex-analog/presets.json": PRESETS}),
    cli("preset-delete", ["preset", "delete", "fast"], files={"config/apex-analog/presets.json": PRESETS}),
    cli("preset-no-name", ["preset", "save"]),
    cli("save-yes", ["save", "--yes"]),
    cli("save-asks", ["save"], input="yes"),
    cli("save-no", ["save"], input="no"),
    cli("save-slot", ["save", "--slot", "4", "--yes"]),
    cli("save-bad-slot", ["save", "--slot", "6", "--yes"]),
    cli("unknown-command", ["nope"]),
    *LIVE_CASES,
    *MODE_CASES,
]

if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "tests"), exist_ok=True)
    with open(os.path.join(HERE, "tests", "keyboard.json"), "w") as f:
        json.dump(CASES, f, indent=1, ensure_ascii=False)
        f.write("\n")
    record.save(os.path.join(HERE, "tests", "cli.json"), CLI_CASES)
    print(f"{len(CASES)} keyboard cases, {sum(len(c['calls']) for c in CASES)} calls; {len(CLI_CASES)} command lines")
