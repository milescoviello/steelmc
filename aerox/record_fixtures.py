#!/usr/bin/env python3
"""Record aerox.py's mouse traffic and output for every case below into tests/fixtures.json, for the Rust aerox to
replay (see hid/record.py). Run it after changing aerox.py; CI checks the file is current."""
import os
import select
import socket
import sys
import tempfile
from unittest import mock

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "hid")]

import aerox  # noqa: E402
import record  # noqa: E402
from test_aerox import SimulatedMouse, reply  # noqa: E402

WOW = "00001874"
real_select, real_write = select.select, os.write


class Mouse(SimulatedMouse):
    """The tests' mouse, plus what they don't need: replies that never come, the dongle's unasked link messages, a write
    the mouse refuses, writes that it takes but don't apply, and other firmware."""

    def __init__(self, sock, drop=0, noisy=False, refuse=None, frozen=False, firmware=b"1.2.4", **state):
        super().__init__(sock)
        self.sock, self.drop, self.noisy, self.refuse, self.frozen, self.firmware = sock, drop, noisy, refuse, frozen, firmware
        for name, value in state.items():
            setattr(self, name, value)

    def receive(self, frame):
        frame = bytes(frame)
        cmd = frame[1]
        if self.drop:
            self.drop -= 1
            return
        if self.noisy:
            self.sock.send(reply(0xBC, 1))  # the dongle says the link is up, unasked, before the answer
        if cmd in (0x90, 0xD0) and frame[2] == 0:
            self.sock.send(reply(*self.firmware))
        elif cmd == self.refuse:
            self.sock.send(reply(cmd, 1))
        elif self.frozen and cmd in aerox.WRITES:
            self.sock.send(reply(cmd, 0))
        else:
            self.sock.send(self.answer(frame))


class Clock:
    """time.monotonic for a recording: it moves only when the tool sleeps, or waits on a reply that doesn't come."""

    def __init__(self):
        self.now = 1000.0

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds

    def select(self, r, w, x, timeout=None):
        ready = real_select(r, w, x, 0)
        if not ready[0] and timeout:
            self.now += timeout
        return ready


def case(name, argv, input=None, kind="dongle", bcd=aerox.FIRMWARE_BCD, product=None, files=None, **state):
    """One command line against a simulated mouse. Arguments may name files in $DIR, a folder holding `files` first;
    the files left there afterwards are kept too."""
    ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    fd = os.dup(ours.fileno())
    sim = Mouse(theirs, **state)
    clock = Clock()

    def write(target, data):
        if target != fd:
            return real_write(target, data)
        sim.receive(data)
        return len(data)

    try:
        with tempfile.TemporaryDirectory() as folder:
            for file, content in (files or {}).items():
                with open(os.path.join(folder, file), "w") as f:
                    f.write(content)
            args = [a.replace("$DIR", folder) for a in argv]
            opened = lambda: aerox.Aerox("/dev/fake", kind, bcd, fd=fd, product=product)  # noqa: E731
            with mock.patch.object(aerox.Aerox, "open", opened), mock.patch("os.write", write), \
                    mock.patch("time.sleep", clock.sleep), mock.patch("time.monotonic", clock.monotonic), \
                    mock.patch("select.select", clock.select):
                result = record.run(name, argv, lambda: aerox.main(args), record.Tracer(fd), input=input)
            for stream in ("stdout", "stderr"):
                result[stream] = result[stream].replace(folder, "$DIR")
            after = {}
            for file in sorted(os.listdir(folder)):
                with open(os.path.join(folder, file)) as f:
                    after[file] = f.read()
            result.update(kind=kind, bcd=bcd, product=product, files=files or {}, after=after)
            return result
    finally:
        for end in (ours, theirs):
            end.close()


CHANGED = bytearray(b"".join(aerox.DEFAULTS))
CHANGED[45:50] = aerox.parse_action("alt+tab")  # side 12
CHANGED[25:30] = aerox.parse_action("media:mute")  # dpi
BACKUP = """{
 "tool": "aerox 0.2.0",
 "firmware": "1.2.4",
 "polling_hz": 500,
 "dpi": {"count": 3, "current": 1, "levels": [9, 18, 38], "dpi": [800, 1600, 3200]},
 "sleep_ms": 600000,
 "low_power": true,
 "lighting": {"brightness": 8, "idle_brightness": 2, "smart": false, "idle_timeout_ms": 60000},
 "reactive": {"enabled": false, "random": true, "color": "00ff80"},
 "button_records": "%s"
}""" % CHANGED.hex()
ODD_BACKUP = BACKUP.replace('"levels": [9, 18, 38], "dpi": [800, 1600, 3200]', '"levels": [9, 1, 38], "dpi": [800, null, 3200]')
CASES = [
    case("status", []),
    case("status-named", ["status"]),
    case("status-json", ["--json"]),
    case("status-json-after", ["status", "--json"]),
    case("status-wired", ["status"], kind="wired"),
    case("status-wired-json", ["--json"], kind="wired"),
    case("status-link-down", ["status"], link=False),
    case("status-link-down-json", ["--json"], link=False),
    case("status-charging", [], battery=0x80 | 21),
    case("status-odd-values", [], polling=7, levels=[4, 1, 13, 27, 38], light=[3, 0, 0, 0, 0, 0, 0, 0],
         reactive=[1, 1, 0, 0, 0], sleep=90000),
    case("status-wow", ["status"], bcd="0152", product=WOW, firmware=b"1.5.2"),
    case("status-wow-json", ["--json"], bcd="0152", product=WOW, firmware=b"1.5.2"),
    case("wow-battery", ["battery"], bcd="0152", product=WOW, firmware=b"1.5.2"),
    case("wow-wrong-bcd", ["status"], bcd="0124", product=WOW),
    case("other-firmware-bcd", ["status"], bcd="0125"),
    case("other-mouse-firmware", ["battery"], firmware=b"1.2.5"),
    case("stray-link-messages", ["battery"], noisy=True),
    case("lost-reply", ["battery"], drop=1),
    case("info", ["info"]),
    case("info-json", ["info", "--json"]),
    case("info-wired", ["info"], kind="wired"),
    case("info-link-down", ["info"], link=False),
    case("battery", ["battery"]),
    case("battery-json", ["battery", "--json"]),
    case("battery-link-down", ["battery"], link=False),
    case("dpi", ["dpi"]),
    case("dpi-json", ["dpi", "--json"]),
    case("dpi-set", ["dpi", "400,800,1600", "--stage", "2"]),
    case("dpi-set-json", ["dpi", "800", "--json"]),
    case("dpi-stage", ["dpi", "--stage", "3"]),
    case("dpi-stage-missing", ["dpi", "--stage", "9"]),
    case("dpi-set-stage-missing", ["dpi", "400,800", "--stage", "3"]),
    case("dpi-not-numbers", ["dpi", "fast"]),
    case("dpi-not-hundreds", ["dpi", "450"]),
    case("dpi-too-high", ["dpi", "20000"]),
    case("dpi-too-many", ["dpi", "100,200,300,400,500,600"]),
    case("dpi-not-taken", ["dpi", "400"], frozen=True),
    case("dpi-refused", ["dpi", "400"], refuse=0x6D),
    case("dpi-stage-not-taken", ["dpi", "--stage", "2"], frozen=True),
    case("polling-not-taken", ["polling", "500"], frozen=True),
    case("sleep-not-taken", ["sleep", "1"], frozen=True),
    case("low-power-not-taken", ["low-power", "on"], frozen=True),
    case("light-not-taken", ["light", "--brightness", "3"], frozen=True),
    case("reactive-not-taken", ["reactive", "off"], frozen=True),
    case("bind-not-taken", ["bind", "left", "mouse5"], frozen=True),
    case("polling", ["polling"]),
    case("polling-set", ["polling", "500"]),
    case("polling-same", ["polling", "1000"]),
    case("polling-json", ["polling", "250", "--json"]),
    case("polling-bad", ["polling", "300"]),
    case("sleep", ["sleep"]),
    case("sleep-set", ["sleep", "2.5"]),
    case("sleep-off-json", ["sleep", "0", "--json"]),
    case("sleep-seconds", ["sleep"], sleep=30000),
    case("sleep-too-long", ["sleep", "25"]),
    case("sleep-not-half", ["sleep", "0.2"]),
    case("low-power", ["low-power"]),
    case("low-power-on", ["low-power", "on"]),
    case("low-power-off-json", ["low-power", "off", "--json"], low_power=1),
    case("buttons", ["buttons"]),
    case("buttons-changed", ["buttons"], records=CHANGED),
    case("buttons-json", ["buttons", "--json"], records=CHANGED),
    case("buttons-odd", ["buttons"], records=bytearray(b"".join(aerox.DEFAULTS[:3])) + bytes([0x51, 0x99, 0, 0, 0, 0x61, 0x77, 0, 0, 0, 0x99, 1, 2, 3, 4, 0x51, 0, 0, 0, 0]) + bytearray(b"".join(aerox.DEFAULTS[7:]))),
    case("bind", ["bind", "side 12", "alt+tab"]),
    case("bind-json", ["bind", "s3", "media:mute", "--json"]),
    case("bind-mouse", ["bind", "tilt-left", "mouse4"]),
    case("bind-nothing", ["bind", "wheel down", "nothing"]),
    case("bind-unknown-button", ["bind", "side 13", "mouse4"]),
    case("bind-unknown-key", ["bind", "left", "ctrl+banana"]),
    case("bind-unknown-media", ["bind", "left", "media:louder"]),
    case("bind-too-many-keys", ["bind", "left", "a+b+c+d+e"]),
    case("bind-wow", ["bind", "left", "mouse4"], bcd="0152", product=WOW, firmware=b"1.5.2"),
    case("light", ["light"]),
    case("light-set", ["light", "--brightness", "10", "--smart", "off", "--idle-minutes", "1"]),
    case("light-json", ["light", "--idle-brightness", "0", "--json"]),
    case("light-too-bright", ["light", "--brightness", "16"]),
    case("light-odd-timeout", ["light", "--idle-minutes", "0.7"]),
    case("color", ["color", "1", "ff0000"]),
    case("color-all", ["color", "all", "#00FF00"]),
    case("color-clear", ["color", "clear"]),
    case("color-no-zone", ["color", "4", "ff0000"]),
    case("color-missing", ["color", "2"]),
    case("color-bad", ["color", "2", "red"]),
    case("reactive", ["reactive"]),
    case("reactive-off", ["reactive", "off"]),
    case("reactive-set-json", ["reactive", "on", "--random", "on", "--color", "00ffff", "--json"]),
    case("reactive-bad-color", ["reactive", "--color", "teal"]),
    case("save-yes", ["save"], input="y"),
    case("save-yes-word", ["save", "config"], input=" Yes "),
    case("save-no", ["save"], input="no"),
    case("save-flag", ["save", "lighting", "--yes"]),
    case("save-low-battery", ["save", "--yes"], battery=2),
    case("save-low-battery-charging", ["save", "--yes"], battery=0x80 | 2),
    case("save-bad", ["save", "everything", "--yes"]),
    case("backup", ["backup", "$DIR/mouse.json"]),
    case("restore", ["restore", "$DIR/mouse.json"], files={"mouse.json": BACKUP}),
    case("restore-odd-dpi", ["restore", "$DIR/mouse.json"], files={"mouse.json": ODD_BACKUP}),
    case("restore-same", ["restore", "$DIR/mouse.json"],
         files={"mouse.json": BACKUP.replace('"sleep_ms": 600000', '"sleep_ms": 300000')}),
    case("version", ["--version"]),
    case("unknown-command", ["loud"]),
]

if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "tests"), exist_ok=True)
    record.save(os.path.join(HERE, "tests", "fixtures.json"), CASES)
    print(f"{len(CASES)} cases")
