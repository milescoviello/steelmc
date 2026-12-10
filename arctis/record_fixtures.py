#!/usr/bin/env python3
"""Record arctis.py's device traffic and output for every case below into tests/fixtures.json, for the Rust arctis
to replay (see hid/record.py). Run it after changing arctis.py; CI checks the file is current."""
import os
import socket
import sys
from unittest import mock

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "hid")]

import arctis  # noqa: E402
import record  # noqa: E402
from test_arctis import SimulatedTransmitter, int8  # noqa: E402


class Transmitter(SimulatedTransmitter):
    """The tests' transmitter, plus the states those tests don't need: starting up, ignoring writes, other firmware,
    odd status bytes and radio version strings."""

    def __init__(self, sock, starting=False, frozen=False, transmitter=(1, 1), status=None, radio=b"0952" + b"0955"):
        super().__init__(sock)
        self.starting, self.frozen, self.transmitter, self.status, self.radio = starting, frozen, transmitter, status, radio

    def receive(self, frame):
        cmd = bytes(frame)[1]
        if cmd == 0x20 and self.starting:
            self.frames.append(bytes(frame))
            return self.reply(bytes([0x55]))
        if cmd == 0x20 and self.status is not None:
            self.frames.append(bytes(frame))
            return self.reply(self.status)
        if cmd == 0x10:
            self.frames.append(bytes(frame))
            minor, major = self.transmitter
            return self.reply(bytes([minor, major, 4, 91, 39, 70, 33, 0, 4, 1]) + self.radio + bytes([2, 71]))
        if self.frozen and cmd in arctis.WRITES:
            self.frames.append(bytes(frame))
            return None
        return super().receive(frame)


def cli(argv, device):
    """arctis.main() for an already open device."""
    args = arctis.parse_args(argv)
    try:
        return arctis.run(args, device)
    except arctis.ArctisError as e:
        print(f"arctis: {e}", file=sys.stderr)
        return 1


def case(name, argv, input=None, settings=None, noisy=False, drop=0, connected=True, **state):
    ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    try:
        sim = Transmitter(theirs, **state)
        sim.settings.update(settings or {})
        sim.noisy, sim.drop, sim.connected = noisy, drop, connected
        device = arctis.Arctis("/dev/fake", arctis.FIRMWARE_BCD, fd=ours.fileno())

        def write(fd, data):
            sim.receive(data)
            return len(data)

        with mock.patch("os.write", write), mock.patch("time.sleep", lambda *_: None):
            return record.run(name, argv, lambda: cli(argv, device), record.Tracer(ours.fileno()), input=input)
    finally:
        ours.close()
        theirs.close()


CASES = [
    case("status", []),
    case("status-named", ["status"]),
    case("status-json", ["--json", "status"]),
    case("status-disconnected", ["status"], connected=False),
    case("status-disconnected-json", ["--json"], connected=False),
    case("status-starting", ["status"], starting=True),
    case("status-starting-json", ["--json"], starting=True),
    case("status-muted-no-sidetone", [], status=bytes([0xAA, 1, 0x0E, 0x10, 2, 1, int8(-7), 0, int8(-20), 0, 100, 2])),
    case("status-odd-sidetone", ["--json"], status=bytes([0xAA, 1, 0x0F, 0xA0, 1, 0, 0, 1, int8(-20), 33, 67, 1])),
    case("info", ["info"]),
    case("info-json", ["--json", "info"]),
    case("info-odd-radio", ["--json", "info"], radio=b"09\xff2" + b"\x00095"),
    case("info-odd-radio-text", ["info"], radio=b"09\xff2" + b"\x00095"),
    case("other-firmware", ["status"], transmitter=(1, 2)),
    case("stray-reports", ["status"], noisy=True),
    case("stray-reports-setting", ["sidetone", "medium"], noisy=True),
    case("lost-replies", ["status"], drop=2),
    case("no-reply", ["status"], drop=3),
    case("sidetone", ["sidetone"]),
    case("sidetone-json", ["--json", "sidetone"]),
    case("sidetone-odd", ["sidetone"], settings={"sidetone": -20}),
    case("sidetone-odd-json", ["--json", "sidetone"], settings={"sidetone": -20}),
    *[case(f"sidetone-{level}", ["sidetone", level]) for level in arctis.SIDETONE],
    case("sidetone-set-json", ["--json", "sidetone", "high"]),
    case("sidetone-not-taken", ["sidetone", "high"], frozen=True),
    case("mic", ["mic"]),
    case("mic-set", ["mic", "-12"]),
    case("mic-lowest", ["mic", "-25"]),
    case("mic-zero-json", ["--json", "mic", "0"]),
    case("mic-too-high", ["mic", "3"]),
    case("mic-too-low", ["mic", "-26"]),
    case("mic-not-taken", ["mic", "-5"], frozen=True),
    case("surround", ["surround"]),
    case("surround-on", ["surround", "on"]),
    case("surround-off-json", ["--json", "surround", "off"], settings={"surround": 1}),
    case("surround-not-taken", ["surround", "on"], frozen=True),
    case("eq", ["eq"]),
    case("eq-json", ["--json", "eq"]),
    case("eq-bass", ["eq", "bass"]),
    case("eq-preset-case", ["eq", "Reference"]),
    case("eq-custom-refused", ["eq", "custom"]),
    case("eq-unknown", ["eq", "loud"]),
    case("eq-two-numbers", ["eq", "1", "2"]),
    case("eq-not-numbers", ["eq", *["x"] * 10]),
    case("eq-too-loud", ["eq", *["11"] * 10]),
    case("eq-bands", ["eq", *["2"] * 5, *["-1.5"] * 5]),
    case("eq-bands-json", ["--json", "eq", "10", "-10", "0", "0.25", "-0.125", "3", "4.5", "1e0", "-2", "7"]),
    case("eq-bands-stored", ["eq"], settings={"preset": 4, "bands": [3 << 22, -(1 << 23), 0, 1, -1, 5 << 23, 0, 0, 0, 10 << 23]}),
    case("eq-bands-not-taken", ["eq", *["1"] * 10], frozen=True),
    case("sleep", ["sleep"]),
    case("sleep-set", ["sleep", "10"]),
    case("sleep-never", ["sleep", "0"]),
    case("sleep-never-json", ["--json", "sleep", "0"]),
    case("sleep-longest", ["sleep", "90"]),
    case("sleep-too-long", ["sleep", "91"]),
    case("sleep-negative", ["sleep", "-1"]),
    case("sleep-odd-seconds", ["sleep"], settings={"sleep": 150}),
    case("sleep-not-taken", ["sleep", "5"], frozen=True),
    case("save-no", ["save"], input="no"),
    case("save-yes", ["save"], input="yes"),
    case("save-yes-spaces", ["save"], input="  yes  "),
    case("save-flag", ["save", "--yes"]),
    case("save-json", ["--json", "save", "--yes"]),
    case("version", ["--version"]),
    case("unknown-command", ["loud"]),
    case("bad-level", ["sidetone", "loud"]),
    case("mic-not-a-number", ["mic", "loud"]),
]

if __name__ == "__main__":
    record.save(os.path.join(HERE, "tests", "fixtures.json"), CASES)
    print(f"{len(CASES)} cases")
