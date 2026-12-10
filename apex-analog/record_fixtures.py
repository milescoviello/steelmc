#!/usr/bin/env python3
"""Record apex_analog.py's keyboard traffic and results into tests/keyboard.json, for the Rust apex-analog to replay
(see hid/record.py). Each case opens the keyboard directly, as the daemon does, against a simulated keyboard that answers
every allowed read from its own state and applies every allowed write. Run it after changing apex_analog.py; CI checks
the file is current."""
import json
import os
import socket
import struct
import sys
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

if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "tests"), exist_ok=True)
    with open(os.path.join(HERE, "tests", "keyboard.json"), "w") as f:
        json.dump(CASES, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"{len(CASES)} cases, {sum(len(c['calls']) for c in CASES)} calls")
