#!/usr/bin/env python3
"""Record what gui.py's pages do in every case below into tests/*.json, for the Rust app to replay: the device calls
each step makes, and what the page shows after it (only what changed since the step before). Run it after changing
gui.py; CI checks the files are current. Nothing goes on screen, and fakes stand in for every device."""
import json
import os
import sys

os.environ["QT_QPA_PLATFORM"] = "offscreen"
HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)

import gui  # noqa: E402  (first: it puts the device modules on the path)
import aerox  # noqa: E402
from test_gui import FakeMouse, Inline  # noqa: E402


def plain(value):
    """Device calls as JSON: bytes as hex, tuples as lists, every key a string."""
    if isinstance(value, (bytes, bytearray)):
        return value.hex()
    if isinstance(value, (list, tuple)):
        return [plain(v) for v in value]
    if isinstance(value, dict):
        return {str(k): plain(v) for k, v in value.items()}
    return value


def combo(box):
    return [box.currentIndex(), [box.itemText(i) for i in range(box.count())]]


def status(line):
    return [line.text(), line.property("kind") or ""]


# ---- the mouse page ----


def mouse_view(page):
    picker = page.picker
    return {
        "connection": page.connection.text(), "firmware": page.firmware.text(), "battery": page.battery_label.text(),
        "meter": [page.meter.level, page.meter.charging, page.meter.toolTip()], "retry": not page.retry.isHidden(),
        "content": page.content.isEnabled(), "status": status(page.status),
        "stages": [[use.isChecked(), use.isEnabled(), spin.value(), spin.isEnabled()] for use, spin in page.stage_rows],
        "stage_count": combo(page.stage_count), "polling": combo(page.polling), "sleep": combo(page.sleep),
        "low_power": page.low_power.isChecked(), "brightness": page.brightness.value(),
        "idle_brightness": page.idle_brightness.value(), "idle_timeout": combo(page.idle_timeout),
        "smart": page.smart.isChecked(), "reactive": page.reactive.isChecked(),
        "reactive_random": page.reactive_random.isChecked(), "reactive_color": page.reactive_color.color,
        "zones": [swatch.color for swatch in page.zones],
        "caps": {name: [cap.detail, cap.marked, cap.isChecked()] for name, cap in page.caps.items()},
        "editing": page.editing.text(), "bind": [page.bind_button.text(), page.bind_button.isEnabled()],
        "default": page.default_button.isEnabled(),
        "picker": [picker.kind.currentData(), picker.keys_edit.currentText(), picker.mouse_number.currentData(),
                   picker.media_key.currentData()],
        "save": page.save_button.isEnabled(), "undo": page.undo_button.isEnabled(),
    }


def mouse_fail(device, kind, message):
    device.fail = {"unreachable": aerox.MouseUnreachable, "refused": aerox.AeroxError}[kind](message) if kind else None


def pick_data(box, value):
    index = box.findData(value)
    assert index >= 0, value
    box.setCurrentIndex(index)


def swatch(widget, color):
    widget.set_color(color)
    widget.picked.emit(color)


MOUSE_STEPS = {
    "refresh": lambda p, d: p.refresh(),
    "poll": lambda p, d: p.poll(),
    "wait_timers": lambda p, d: [t.stop() or t.timeout.emit() for t in (p.dpi_timer, p.light_timer) if t.isActive()],
    "fail": lambda p, d, kind, message="": mouse_fail(d, kind, message),
    "data": lambda p, d, changes: d.data.update(changes),
    "confirm": lambda p, d, answer: setattr(p, "confirm", (lambda *_: answer)),
    "spin": lambda p, d, i, value: p.stage_rows[i][1].setValue(value),
    "stage": lambda p, d, i: p.stage_rows[i][0].click(),
    "stage_count": lambda p, d, n: p.stage_count.setCurrentIndex(n - 1),
    "polling": lambda p, d, hz: pick_data(p.polling, hz),
    "sleep": lambda p, d, ms: pick_data(p.sleep, ms),
    "low_power": lambda p, d, on: p.low_power.setChecked(on),
    "brightness": lambda p, d, value: p.brightness.setValue(value),
    "idle_brightness": lambda p, d, value: p.idle_brightness.setValue(value),
    "idle_timeout": lambda p, d, ms: pick_data(p.idle_timeout, ms),
    "smart": lambda p, d, on: p.smart.setChecked(on),
    "reactive": lambda p, d, on: p.reactive.setChecked(on),
    "reactive_random": lambda p, d, on: p.reactive_random.setChecked(on),
    "reactive_color": lambda p, d, color: swatch(p.reactive_color, color),
    "zone": lambda p, d, zone, color: swatch(p.zones[zone], color),
    "clear_zones": lambda p, d: p.clear_zones.click(),
    "cap": lambda p, d, name: p.caps[name].click(),
    "kind": lambda p, d, kind: pick_data(p.picker.kind, kind),
    "keys": lambda p, d, text: p.picker.keys_edit.setCurrentText(text),
    "mouse_number": lambda p, d, value: pick_data(p.picker.mouse_number, value),
    "media": lambda p, d, value: pick_data(p.picker.media_key, value),
    "bind": lambda p, d: p.bind_button.click(),
    "default": lambda p, d: p.default_button.click(),
    "save": lambda p, d: p.save_button.click(),
    "undo": lambda p, d: p.undo_button.click(),
    "retry": lambda p, d: p.retry.click(),
}


def mouse_page():
    device = FakeMouse()
    return gui.MousePage(device, Inline(), lambda *_: True), device


def mouse_calls(device):
    calls, device.calls[:] = list(device.calls), []
    return plain([[method, list(args), kwargs] for method, args, kwargs in calls])


ASLEEP = "The mouse isn't connected. It's off, asleep or out of range: move it and retry."
MOUSE_CASES = [
    ("loads", []),
    ("dpi-edits-wait-then-send-every-stage", [["spin", 1, 900], ["spin", 2, 1300], ["wait_timers"]]),
    ("dpi-rounds-down", [["spin", 0, 450], ["wait_timers"]]),
    ("dpi-past-the-top", [["spin", 4, 99999], ["wait_timers"]]),
    ("stage-pick", [["stage", 2]]),
    ("fewer-stages", [["stage", 4], ["stage_count", 2], ["wait_timers"]]),
    ("more-stages", [["data", {"dpi": {"count": 2, "current": 1, "levels": [4, 9, 0, 0, 0], "dpi": [400, 800, None, None, None]}}],
                     ["refresh"], ["stage_count", 4], ["wait_timers"]]),
    ("sleep-and-low-power", [["sleep", 600000], ["low_power", True]]),
    ("sleep-outside-the-menu", [["data", {"sleep_ms": 1800000}], ["refresh"], ["sleep", 0]]),
    ("polling", [["polling", 500], ["polling", 125]]),
    ("unknown-polling-rate", [["data", {"polling": {"index": 9, "hz": None}}], ["refresh"]]),
    ("lighting-one-change-per-drag", [["brightness", 10], ["brightness", 9], ["brightness", 8], ["wait_timers"]]),
    ("lighting-every-control", [["idle_brightness", 4], ["idle_timeout", 120000], ["smart", False], ["wait_timers"]]),
    ("idle-timeout-outside-the-menu", [["data", {"lighting": {"brightness": 3, "idle_brightness": 0, "smart": False,
                                                              "idle_timeout_ms": 45000}}], ["refresh"]]),
    ("reactive", [["reactive", False], ["reactive_random", True], ["reactive_color", "ff0000"]]),
    ("zone-colours-are-not-saved", [["zone", 1, "ff0000"], ["zone", 0, "00ff00"], ["clear_zones"]]),
    ("bind-alt-tab", [["cap", "side 2"], ["keys", "alt+tab"], ["bind"]]),
    ("picking-shows-the-action", [["cap", "side 12"], ["cap", "dpi"], ["cap", "side 11"], ["cap", "wheel up"],
                                  ["cap", "left"]]),
    ("bad-keys-are-a-message", [["cap", "side 2"], ["keys", "banana"], ["bind"]]),
    ("empty-keys-are-a-message", [["cap", "side 2"], ["keys", ""], ["bind"]]),
    ("other-kinds", [["cap", "side 3"], ["kind", "dpi"], ["bind"], ["kind", "scroll-up"], ["bind"], ["kind", "none"],
                     ["bind"], ["kind", "media"], ["media", "media:mute"], ["bind"], ["kind", "mouse"],
                     ["mouse_number", "mouse4"], ["bind"]]),
    ("reset-to-default", [["cap", "side 12"], ["default"]]),
    ("save-asks-first", [["confirm", False], ["low_power", True], ["save"]]),
    ("save", [["low_power", True], ["save"]]),
    ("undo", [["low_power", True], ["undo"]]),
    ("reload-while-changed-keeps-the-backup", [["low_power", True], ["data", {"backup": {"marker": "later"}}], ["refresh"],
                                               ["undo"]]),
    ("asleep-then-retry", [["fail", "unreachable", ASLEEP], ["refresh"], ["fail", None], ["retry"]]),
    ("poll-notices-sleep-and-waking", [["fail", "unreachable", "asleep"], ["poll"], ["fail", None], ["poll"], ["poll"]]),
    ("write-loses-the-mouse", [["fail", "unreachable", "asleep"], ["polling", 500]]),
    ("refused-write", [["fail", "refused", "The mouse refused it."], ["polling", 500]]),
    ("charging-through-a-cable", [["data", {"connection": "wired", "battery": {"level": 21, "percent": 100,
                                                                                "charging": True}}], ["refresh"]]),
    ("low-battery", [["data", {"battery": {"level": 3, "percent": 10, "charging": False}}], ["poll"]]),
]


# ---- running the cases ----


def diff(before, after):
    return {k: v for k, v in after.items() if before.get(k) != v}


def record(cases, make, steps, view, calls):
    """{"device": what the fake device starts with, "cases": [...]}."""
    out = []
    for name, script in cases:
        page, device = make()
        page.refresh()
        shown = view(page)
        record_steps = [{"calls": calls(device), "view": shown}]
        for step in script:
            steps[step[0]](page, device, *step[1:])
            now = view(page)
            record_steps.append({"step": step, "calls": calls(device), "view": diff(shown, now)})
            shown = now
        out.append({"name": name, "steps": record_steps})
    return {"device": plain(make()[1].data), "cases": out}


def save(name, recording):
    with open(os.path.join(HERE, "tests", name), "w") as f:
        json.dump(recording, f, indent=1)
        f.write("\n")
    print(f"{name}: {len(recording['cases'])} cases")


if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "tests"), exist_ok=True)
    save("mouse.json", record(MOUSE_CASES, mouse_page, MOUSE_STEPS, mouse_view, mouse_calls))
