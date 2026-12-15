#!/usr/bin/env python3
"""Record steelmc_devices.py's output, and its traffic with simulated devices, for every case below into
tests/fixtures.json, for the Rust steelmc-devices to replay (see hid/record.py). Each case runs against a made-up /sys
tree, kept in the file too. Run it after changing steelmc_devices.py, gear.py or a definition; CI checks the file is
current."""
import functools
import json
import os
import select
import shutil
import socket
import sys
import tempfile
import types
from unittest import mock

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "hid")]

import gear  # noqa: E402
import record  # noqa: E402
import steelmc_devices as sd  # noqa: E402

KERNEL = "6.12.0-steelmc"
DEBIAN = 'NAME="Debian GNU/Linux"\nPRETTY_NAME="Debian GNU/Linux 13 (trixie)"\nID=debian\n'
ARCTIS = bytes.fromhex("06c0ff0901a10106c1ff150026ff00750809f09540810209f19540910209f2960202b102c0")
MEDIA = bytes.fromhex("050c0901a101850115002601ff1900290175089501810209008102c0")
KEYBOARD = bytes.fromhex("05010906a101050719e029e715002501750195088102c0")
FAMILIES = sd.families()
real_open, real_write, real_select = os.open, os.write, select.select


class Tree:
    """A made-up /sys: USB devices with their interfaces, and the hidraw class linking back into them."""

    def __init__(self, root, os_release=DEBIAN):
        self.root, self.nodes = root, 0
        os.makedirs(os.path.join(root, "usb"))
        os.makedirs(os.path.join(root, "hidraw"))
        if os_release is not None:
            self.write("etc/os-release", os_release)

    def write(self, path, content):
        path = os.path.join(self.root, path)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(content if isinstance(content, bytes) else content.encode())

    def device(self, port, pid, name=None, bcd="0100", vendor="1038", interfaces=()):
        """interfaces: (number, report descriptor) for each HID interface."""
        base = f"usb/{port}"
        for attr, value in (("idVendor", vendor), ("idProduct", pid), ("bcdDevice", bcd), ("product", name)):
            if value is not None:
                self.write(f"{base}/{attr}", value + "\n")
        for number, descriptor in interfaces:
            intf = f"{base}/{port}:1.{number}"
            for attr, value in (("bInterfaceNumber", f"{number:02x}"), ("bInterfaceClass", "03"),
                                ("bInterfaceSubClass", "00"), ("bInterfaceProtocol", "00")):
                self.write(f"{intf}/{attr}", value + "\n")
            node = f"hidraw{self.nodes}"
            self.nodes += 1
            hid = f"{intf}/0003:{vendor.upper()}:{pid.upper()}.{self.nodes:04X}"
            self.write(f"{hid}/report_descriptor", descriptor)
            self.write(f"{hid}/uevent", f"DRIVER=hid-generic\nHID_ID=0003:0000{vendor.upper()}:0000{pid.upper()}\n")
            os.makedirs(os.path.join(self.root, hid, "hidraw", node))
            os.makedirs(os.path.join(self.root, "hidraw", node))
            os.symlink(os.path.relpath(os.path.join(self.root, hid), os.path.join(self.root, "hidraw", node)),
                       os.path.join(self.root, "hidraw", node, "device"))

    def gear(self, port, pid, bcd="0100"):
        """A device a definition covers, with its control interface where the definition looks for it, and a keyboard
        interface beside it that must never be picked."""
        family, product = FAMILIES[pid]
        number = product["interface"]
        if product.get("usage_page") is not None:
            page, usage = product["usage_page"], product.get("usage") or 1
            control = bytes([0x06, page & 0xFF, page >> 8, 0x09, usage, 0xA1, 0x01, 0xC0])
        else:
            control = ARCTIS
        other = number + 1 if number == 0 else 0
        self.device(port, pid, "SteelSeries " + product["name"], bcd, interfaces=sorted([(other, KEYBOARD), (number, control)]))

    def entries(self):
        """The tree as it's stored: ["d", path], ["f", path, text], ["b", path, hex] and ["l", path, target]."""
        out = []
        for here, dirs, files in os.walk(self.root):
            dirs.sort()
            for name in sorted(dirs + files):
                path = os.path.join(here, name)
                rel = os.path.relpath(path, self.root)
                if os.path.islink(path):
                    out.append(["l", rel, os.readlink(path)])
                elif os.path.isdir(path):
                    out.append(["d", rel])
                else:
                    with open(path, "rb") as f:
                        data = f.read()
                    out.append(["b", rel, data.hex()] if name == "report_descriptor" else ["f", rel, data.decode()])
        return out


BENCH_GEAR = ["1824", "1838", "1832", "1124", "171e", "170e", "1870", "2001", "1702", "12ec", "230a", "1612", "150d",
              "1b04", "1622", "1260", "2202", "22a1", "1646", "1642", "1644", "1206", "1228", "220e", "12e0", "1210",
              "12f2", "1a05", "1630"]


def bench(tree):
    tree.device("1-1", "12c2", "SteelSeries Arctis 9", "0101", interfaces=[(0, ARCTIS), (1, MEDIA)])
    tree.device("1-2", "c52b", "Someone else's receiver", "1211", vendor="046d")
    tree.device("1-3", "9999")
    tree.device("1-4", "2230", "Arctis Nova 5")
    tree.device("1-5", "1641", "SteelSeries Bootloader", "0001")
    tree.device("1-6", "12C4", "SteelSeries Arctis 9 Audio")
    for i, pid in enumerate(BENCH_GEAR):
        tree.gear(f"2-{i + 1}", pid)
    tree.write("usb/3-9:1.0/idVendor", "1038\n")  # an interface listed beside the devices: never a device itself
    tree.device("usb3", "0003", "xHCI Host Controller", "0612", vendor="1d6b")


SYSTEMS = {
    "empty": lambda tree: None,
    "bench": bench,
    "pair": lambda tree: (tree.device("1-1", "12c2", "SteelSeries Arctis 9", "0101", interfaces=[(0, ARCTIS), (1, MEDIA)]),
                          tree.gear("1-2", "1824")),
    "long": lambda tree: tree.device("1-1", "12c2", "SteelSeries Arctis 9", "0101", interfaces=[(0, ARCTIS * 60), (1, MEDIA * 60)]),
    "gentoo": lambda tree: (tree.write("etc/os-release", "NAME=Gentoo\nPRETTY_NAME='Gentoo Linux'\n"), tree.gear("1-1", "1824")),
    "bare": lambda tree: tree.gear("1-1", "1824"),
}


class Device:
    """A device that answers each report from a table of report prefixes (hex, report ID first), or echoes the
    command back when asked to, and otherwise stays quiet. `waiting` is sent before anything is asked."""

    def __init__(self, sock, replies=None, echo=False, waiting=()):
        self.sock, self.echo = sock, echo
        self.replies = [(bytes.fromhex(prefix), reply) for prefix, reply in (replies or {}).items()]
        for report in waiting:
            sock.send(report)

    def receive(self, report):
        report = bytes(report)
        for prefix, reply in self.replies:
            if report.startswith(prefix):
                self.sock.send(reply)
                return
        if self.echo:
            self.sock.send(bytes([report[1], 0]).ljust(64, b"\0"))


def pad(data, length=64):
    return bytes(data).ljust(length, b"\0")


roots = {}


def system(name):
    if name not in roots:
        root = tempfile.mkdtemp(prefix=f"steelmc-devices-{name}-")
        tree = Tree(root, os_release=None if name == "bare" else DEBIAN)
        SYSTEMS[name](tree)
        roots[name] = (root, tree.entries())
    return roots[name][0]


def files(folder):
    out = {}
    for here, _, names in os.walk(folder):
        for name in names:
            with open(os.path.join(here, name)) as f:
                out[os.path.relpath(os.path.join(here, name), folder)] = f.read()
    return out


def case(name, argv, on="bench", replies=None, echo=False, waiting=(), remembered=None, denied=False):
    """One command line against the made-up /sys `on`, with any device it opens answering from `replies`.
    `remembered` is the settings file's text before, if there is one."""
    root = system(on)
    config = tempfile.mkdtemp(prefix="steelmc-devices-config-")
    if remembered is not None:
        os.makedirs(os.path.join(config, "steelmc"))
        with open(os.path.join(config, "steelmc", "devices.json"), "w") as f:
            f.write(remembered)
    before = files(config)
    ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    fd = os.dup(ours.fileno())
    sim = Device(theirs, replies, echo, waiting)
    opened = []

    def open_node(path, flags, *rest, **kwargs):
        if not str(path).startswith("/dev/hidraw"):
            return real_open(path, flags, *rest, **kwargs)
        if denied:
            raise PermissionError(13, "Permission denied", path)
        opened.append(path)
        return fd

    def write(target, data):
        if target != fd:
            return real_write(target, data)
        sim.receive(data)
        return len(data)

    def ioctl(target, request, arg=0, *rest):
        sim.receive(arg)
        return len(arg)

    patches = [
        mock.patch("os.open", open_node), mock.patch("os.write", write), mock.patch("fcntl.ioctl", ioctl),
        mock.patch("select.select", lambda r, w, x, timeout=None: real_select(r, w, x, 0)),
        mock.patch("time.sleep", lambda *_: None), mock.patch("os.uname", lambda: types.SimpleNamespace(release=KERNEL)),
        mock.patch.dict(os.environ, {"XDG_CONFIG_HOME": config}),
        mock.patch.object(sd, "scan", functools.partial(sd.scan, os.path.join(root, "usb"))),
        mock.patch.object(sd, "report", functools.partial(sd.report, os_release=os.path.join(root, "etc", "os-release"))),
        mock.patch.object(gear, "find_node", functools.partial(gear.find_node, hidraw=os.path.join(root, "hidraw"))),
    ]
    try:
        for patch in patches:
            patch.start()
        result = record.run(name, argv, lambda: sd.main(argv), record.Tracer(fd))
    finally:
        for patch in reversed(patches):
            patch.stop()
        if not opened:
            os.close(fd)
        ours.close()
        theirs.close()
    result.update(system=on, opened=opened[0] if opened else None, denied=denied, files=before, after=files(config))
    shutil.rmtree(config)
    return result


def first_of_each_family():
    seen, out = set(), []
    for pid, (family, _) in FAMILIES.items():
        if family["family"] not in seen:
            seen.add(family["family"])
            out.append(pid)
    return out


BATTERY = {"00d2": pad([0xD2, 0x80 | 15]), "0092": pad([0x92, 0x80 | 15])}  # level 15 of 21, charging
NOVA = {"00b0": pad([0xB0, 0, 3, 0x01, 70, 30], 128)}
SLOT = {"00e2": pad([3])}
VALUES = [
    # (setting, value or None, product): every kind of setting, with values that fit and values that don't
    ("polling_rate", "500", "1824"), ("polling_rate", "2000", "1824"), ("polling_rate", None, "1824"),
    ("logo_color", "ff8000", "1824"), ("logo_color", "Red", "1824"), ("logo_color", "#F80", "1824"),
    ("logo_color", "reddish", "1824"), ("logo_color", None, "1824"),
    ("sensitivity", "800,1600", "1824"), ("sensitivity", " 800 , 1650 ", "1824"), ("sensitivity", "1e3", "1824"),
    ("sensitivity", "800,1600,2400,3200,4000,5000", "1824"), ("sensitivity", "90000", "1824"),
    ("sensitivity", "abc", "1824"), ("sensitivity", "inf", "1824"), ("sensitivity", "", "1824"),
    ("sensitivity", None, "1824"), ("sensitivity", "1e400", "1824"), ("sensitivity", "-250", "1824"),
    ("buttons_mapping", "default", "1824"), ("buttons_mapping", "button1=button2,button2=button1", "1824"),
    ("buttons_mapping", "button4=a", "1824"), ("buttons_mapping", "button5=playpause", "1824"),
    ("buttons_mapping", "Button3 = Disabled", "1824"), ("buttons_mapping", "button1=default", "1824"),
    ("buttons_mapping", "button9=button1", "1824"), ("buttons_mapping", "button1=launch-rockets", "1824"),
    ("buttons_mapping", "button1", "1824"), ("buttons_mapping", None, "1824"), ("self_destruct", "now", "1824"),
    ("dim_timer", "30", "1838"), ("dim_timer", "2.7", "1838"), ("dim_timer", "1201", "1838"), ("dim_timer", "-5", "1838"),
    ("sleep_timer", "2", "1838"), ("reactive_color", "off", "1838"), ("reactive_color", "00ff00", "1838"),
    ("reactive_color", None, "1838"), ("rainbow_effect", None, "1838"), ("polling_rate", "1000", "1838"),
    ("buttons_mapping", "button2=scrollup", "1838"),
    ("sensitivity", "400,800,1200", "1832"), ("logo_color", "2000ms:red@0,blue@50,red@100", "1832"),
    ("logo_color", "red", "1832"), ("logo_color", "red@0,blue@200", "1832"), ("logo_color", "red@60,blue@20", "1832"),
    ("logo_color", "red@0,blue@50,green@50", "1832"), ("logo_color", ",".join(["red"] * 15), "1832"),
    ("logo_color", "5 ms : red@0%,blue@100%", "1832"), ("logo_color", "red@x", "1832"), ("logo_color", None, "1832"),
    ("wheel_color", "99999999999999999999ms:red", "1832"),
    ("logo_color", "1000ms:ff00e1@0,ffea00@33,00ccff@66", "170e"), ("logo_color", "10ms:red@0,blue@50,green@100", "170e"),
    ("logo_color", "red@50,blue@50", "170e"), ("logo_color", "40000ms:red@0,blue@100", "170e"),
    ("logo_color", "100ms:red@0,blue@1", "170e"), ("buttons_mapping", "button1=volumeup", "170e"),
    ("brightness", "55", "1124"), ("brightness", "101", "1124"), ("color", "pink", "1124"),
    ("sensitivity", "800:800", "1870"), ("led_brightness", "50", "1870"),
    ("color", "aqua", "2001"), ("default_lighting", None, "2001"),
    ("sensitivity1", "1250", "1702"), ("btn6_mode", "OS", "1702"),
    ("sidetone", "medium", "12ec"), ("equalizer", "3,0,0,0,0,-6", "12ec"), ("equalizer", "flat", "12ec"),
    ("color", "red,w=blue,0x04=green", "1612"), ("color", None, "1612"), ("profile", "3", "1612"),
    ("idle_brightness", "40", "1612"),
    ("actuation", "1.8", "1642"), ("actuation", "1.8,w=0.5", "1642"), ("actuation", "1.80", "1642"),
    ("actuation", "0.25", "1642"), ("actuation", "9.9", "1642"), ("actuation", "1.8,1.5", "1642"),
    ("actuation", "1.8,f1=0.5", "1642"), ("actuation", "1.8,nokey=0.5", "1642"), ("actuation", "1.8,0x1a=0.5", "1642"),
    ("actuation", "w=0.5", "1642"), ("actuation", "", "1642"), ("actuation", None, "1642"),
    ("actuation", "1.8,w= 9", "1642"), ("rapid_trigger", "on", "1642"), ("rapid_trigger", "on", "1644"),
    ("rapid_trigger", "on", "1646"), ("color", "ff0000,0000ff", "150d"), ("color", "red", "150d"),
    ("sidetone", "5", "1b04"), ("color", "red", "1622"), ("color", "red,blue", "1622"), ("color", None, "1622"),
    ("brightness", "8", "1206"), ("color", "00ff00", "1206"),
    ("sidetone", "4", "1260"), ("sleep", "30", "1260"), ("sidetone", "medium", "220e"), ("equalizer", "bass", "220e"),
    ("equalizer", "flat", "2202"), ("equalizer", "1,2,3,4,5,-1,-2,-3,-4,-5", "2202"), ("equalizer", "1,2,3", "2202"),
    ("equalizer", "11,0,0,0,0,0,0,0,0,0", "2202"), ("equalizer", "abc", "2202"), ("equalizer", None, "2202"),
    ("equalizer", "0,0,0,0,0,0,0,0,0,1", "12e0"), ("color", "ff8000", "1210"), ("color", None, "1210"),
    ("equalizer", "1,0,0,0,0,0,0,0,0,-12", "12f2"), ("equalizer", "nan,0,0,0,0,0,0,0,0,0", "12f2"),
    ("color", "blue", "1228"),
    ("rapid_trigger", "on", "1630"), ("actuation", "1.8,w=0.5", "1630"),
]


def value_cases():
    out = []
    for i, (setting, value, pid) in enumerate(VALUES):
        argv = ["set", pid, setting] + ([] if value is None else [value])
        out.append(case(f"set-{i:03d}-{pid}-{setting}", argv, echo=True))
    return out


CASES = [
    case("list", []),
    case("list-named", ["list"]),
    case("list-json", ["--json"]),
    case("list-json-after", ["list", "--json"]),
    case("list-empty", [], on="empty"),
    case("list-empty-json", ["--json", "list"], on="empty"),
    case("probe", ["probe"]),
    case("probe-one", ["probe", "12c2"]),
    case("probe-full-id", ["probe", "1038:12C2"]),
    case("probe-missing", ["probe", "1234"]),
    case("probe-json", ["--json", "probe", "12c2"]),
    case("probe-json-after", ["probe", "1824", "--json"]),
    case("probe-empty", ["probe"], on="empty"),
    case("probe-empty-json", ["probe", "--json"], on="empty"),
    case("report-one", ["report", "12c2"], remembered='{"12c2": {"sidetone": "2", "eq": null}}'),
    case("report-all", ["report"], on="pair", remembered='{"1824": {"polling_rate": "500"}}'),
    case("report-empty-id", ["report", ""], on="pair"),
    case("report-missing", ["report", "1234"]),
    case("report-none", ["report"], on="empty"),
    case("report-long", ["report"], on="long"),
    case("report-gentoo", ["report"], on="gentoo"),
    case("report-no-os-release", ["report", "1824"], on="bare"),
    case("report-remembered-not-an-object", ["report", "1824"], on="pair", remembered="[1, 2]"),
    case("report-remembered-broken", ["report", "1824"], on="pair", remembered='{"1824": '),
    case("udev-rules", ["udev-rules"], on="empty"),
    case("version", ["--version"], on="empty"),
    case("usage-unknown-command", ["bogus"], on="empty"),
    case("usage-settings-without-id", ["settings"], on="empty"),
    case("usage-set-without-setting", ["set", "1824"], on="empty"),
] + [case(f"settings-{pid}", ["settings", pid], on="empty") for pid in first_of_each_family()] + [
    case("settings-json-1824", ["--json", "settings", "1824"], on="empty"),
    case("settings-json-after-2202", ["settings", "2202", "--json"], on="empty"),
    case("settings-json-1838", ["--json", "settings", "1838"], on="empty"),
    case("settings-json-1612", ["--json", "settings", "1612"], on="empty"),
    case("settings-json-12ec", ["--json", "settings", "12ec"], on="empty"),
    case("settings-full-id", ["settings", "1038:1824"], on="empty"),
    case("settings-dedicated", ["settings", "1858"], on="empty"),
    case("settings-dedicated-without-a-tool", ["settings", "12c4"], on="empty"),
    case("settings-unknown", ["settings", "9999"], on="empty"),
    case("show-firmware", ["show", "1824"], replies={"001000": pad([1, 7])},
         remembered='{"1824": {"polling_rate": "500", "reset": null}, "1838": {"dpi": "800"}}'),
    case("show-firmware-json", ["--json", "show", "1824"], replies={"001000": pad([1, 7])},
         remembered='{"1824": {"polling_rate": "500"}}'),
    case("show-silent", ["show", "1824"]),
    case("show-stale-reports-are-read-first", ["show", "1824"], replies={"001000": pad([1, 7])},
         waiting=[pad([0xAA, 1]), pad([0xAA, 2])]),
    case("show-battery", ["show", "1838"], replies=BATTERY),
    case("show-battery-json", ["show", "1838", "--json"], replies=BATTERY),
    case("show-battery-discharging", ["show", "1838"], replies={"00d2": pad([0xD2, 21])}),
    case("show-keyboard-battery", ["show", "1646"], replies=BATTERY),
    case("show-headset", ["show", "2202"], replies=NOVA),
    case("show-headset-json", ["--json", "show", "2202"], replies=NOVA),
    case("show-headset-off", ["show", "2202"], replies={"00b0": pad([0xB0, 0, 0, 0x00], 128)}),
    case("show-headset-percent", ["show", "22a1"], replies=NOVA),
    case("show-two-reads", ["show", "1260"], replies={"0618": pad([6, 0x18, 55], 8), "0624": pad([6, 0x24, 0, 223], 8)}),
    case("show-buds", ["show", "230a"], replies={"00b0": pad([0xB0, 0, 0, 3, 3, 80, 40], 128)}),
    case("show-one-bud", ["--json", "show", "230a"], replies={"00b0": pad([0xB0, 0, 0, 3, 1, 80, 40], 128)}),
    case("show-short-reply", ["show", "1702"], replies={"001000": bytes([1])}),
    case("show-not-plugged-in", ["show", "1720"]),
    case("show-no-permission", ["show", "1824"], denied=True),
    case("show-dedicated", ["show", "1858"]),
    case("show-unknown", ["show", "9999"]),
    case("set-json", ["--json", "set", "1824", "polling_rate", "250"]),
    case("set-json-after", ["set", "1824", "polling_rate", "250", "--json"]),
    case("set-remembered-beside-others", ["set", "1824", "polling_rate", "125"],
         remembered='{"1838": {"dpi": "800"}, "1824": {"logo_color": "red", "polling_rate": "500"}}'),
    case("set-remembered-not-an-object", ["set", "1824", "polling_rate", "125"], remembered='{"1824": "fast"}'),
    case("set-no-answer", ["set", "1838", "polling_rate", "500"]),
    case("set-not-plugged-in", ["set", "1720", "polling_rate", "500"]),
    case("set-no-permission", ["set", "1824", "polling_rate", "500"], denied=True),
    case("save", ["save", "1824"]),
    case("save-waits-for-its-answer", ["save", "1838"], echo=True),
    case("save-active-config", ["save", "1612"], replies=SLOT),
    case("save-config-out-of-range", ["save", "1612"], replies={"00e2": pad([9])}),
    case("save-config-silent", ["save", "1612"]),
    case("save-several-reports", ["save", "1228"]),
    case("save-padded", ["save", "1124"]),
    case("save-not-known", ["save", "150d"]),
    case("save-dedicated", ["save", "1858"]),
] + value_cases()


if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "tests"), exist_ok=True)
    names = [c["name"] for c in CASES]
    duplicates = sorted({n for n in names if names.count(n) > 1})
    if duplicates:
        raise SystemExit(f"duplicate case names: {duplicates}")
    with open(os.path.join(HERE, "tests", "fixtures.json"), "w") as f:
        json.dump({"kernel": KERNEL, "systems": {name: entries for name, (_, entries) in sorted(roots.items())},
                   "cases": CASES}, f, indent=1, ensure_ascii=False)
        f.write("\n")
    for root, _ in roots.values():
        shutil.rmtree(root)
    print(f"{len(CASES)} cases")
