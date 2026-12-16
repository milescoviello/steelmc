#!/usr/bin/env python3
"""Record what gui.py's pages do in every case below into tests/*.json, for the Rust app to replay: the device calls
each step makes, and what the page shows after it (only what changed since the step before). Run it after changing
gui.py; CI checks the files are current. Nothing goes on screen, and fakes stand in for every device."""
import base64
import json
import os
import re
import shutil
import sys
import tempfile
from unittest import mock

os.environ["QT_QPA_PLATFORM"] = "offscreen"
HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)

import gui  # noqa: E402  (first: it puts the device modules on the path)
import aerox  # noqa: E402
from PySide6.QtCore import QPoint, Qt  # noqa: E402
from PySide6.QtWidgets import QComboBox, QLabel, QLineEdit, QPushButton, QSpinBox, QWidget  # noqa: E402
import screenshots  # noqa: E402
from test_gui import FakeGearDevices, FakeHeadset, FakeKeyboard, FakeMouse, Inline  # noqa: E402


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


# ---- the headset page ----


def headset_view(page):
    return {
        "connection": page.connection.text(), "firmware": page.firmware.text(), "retry": not page.retry.isHidden(),
        "content": page.content.isEnabled(), "save": page.save_button.isEnabled(), "status": status(page.status),
        "link": page.link.text(), "battery": page.battery.text(), "chatmix": page.chatmix.text(),
        "mic_state": page.mic_state.text(), "sidetone": combo(page.sidetone), "mic": [page.mic.value(), page.mic_label.text()],
        "surround": page.surround.isChecked(), "sleep": combo(page.sleep), "preset": combo(page.preset),
        "bands": [slider.value() for slider in page.bands], "band_labels": [label.text() for label in page.band_values],
    }


def band_values(page):
    """The value shown above each band: the page doesn't keep them, so find them, in the order they were made."""
    labels = [w for w in page.findChildren(QLabel) if re.fullmatch(r"[+-][0-9]+\.[0-9]", w.text())]
    assert len(labels) == len(page.bands)
    return labels


def activate(box, value):
    pick_data(box, value)
    box.activated.emit(box.currentIndex())


def release(slider, value):
    slider.setValue(value)
    slider.sliderReleased.emit()


def headset_fail(device, message):
    device.fail = gui.arctis.ArctisError(message) if message else None


HEADSET_STEPS = {
    "refresh": lambda p, d: p.refresh(),
    "retry": lambda p, d: p.retry.click(),
    "poll": lambda p, d: p.poll(),
    "fail": lambda p, d, message: headset_fail(d, message),
    "data": lambda p, d, changes: d.data.update(changes),
    "confirm": lambda p, d, answer: setattr(p, "confirm", (lambda *_: answer)),
    "sidetone": lambda p, d, level: activate(p.sidetone, level),
    "mic": lambda p, d, value: release(p.mic, value),
    "surround": lambda p, d: p.surround.click(),
    "sleep": lambda p, d, minutes: activate(p.sleep, minutes),
    "preset": lambda p, d, number: activate(p.preset, number),
    "band": lambda p, d, i, value: p.bands[i].setValue(value),
    "use_bands": lambda p, d: p.use_bands.click(),
    "save": lambda p, d: p.save_button.click(),
}


def headset_page():
    device = FakeHeadset()
    page = gui.HeadsetPage(device, Inline(), lambda *_: True)
    page.band_values = band_values(page)
    return page, device


def headset_calls(device):
    calls, device.calls[:] = list(device.calls), []
    return plain([list(call) for call in calls])


ON = {"ready": True, "connected": True, "rf_status": 1, "battery_mv": 3950, "battery_status": 1, "mic_muted": False, "mic_db": -5,
      "sidetone_on": True, "sidetone_db": -18, "chat": 70, "game": 30, "mode": 1}
HEADSET_CASES = [
    ("loads", []),
    ("each-control-sends-its-setting", [["sidetone", "high"], ["mic", -12], ["surround"], ["sleep", 0], ["preset", 3],
                                        ["band", 0, 25], ["use_bands"]]),
    ("the-same-pick-again-sends-again", [["sidetone", "low"], ["preset", 1], ["sleep", 30]]),
    ("save-asks-first", [["confirm", False], ["save"], ["confirm", True], ["save"]]),
    ("headset-off", [["data", {"status": {**ON, "connected": False}}], ["refresh"]]),
    ("transmitter-starting", [["data", {"status": {"ready": False}}], ["refresh"], ["data", {"status": ON}], ["poll"]]),
    ("no-transmitter-then-retry", [["fail", "No Arctis 9 transmitter found. Is it plugged in?"], ["refresh"], ["fail", None],
                                   ["retry"]]),
    ("poll-shows-the-status", [["data", {"status": {**ON, "chat": 20, "game": 80, "mic_muted": True, "battery_mv": 3601}}],
                               ["poll"]]),
    ("poll-failing-says-nothing", [["fail", "lost the transmitter"], ["poll"]]),
    ("sleep-outside-the-menu", [["data", {"sleep": 2700}], ["refresh"], ["sleep", 45]]),
    ("sidetone-outside-the-menu", [["data", {"sidetone": -10}], ["refresh"]]),
    ("refused-write", [["fail", "The transmitter refused it."], ["sidetone", "medium"]]),
    ("custom-bands-load", [["data", {"bands": [1.5, -2.0, 0.25, 0.35, 0.0, 0.0, 0.0, 0.0, -9.95, 10.0], "preset": 4}],
                           ["refresh"]]),
    ("bands-at-the-limits", [["band", 9, -100], ["band", 1, 100], ["band", 2, 150], ["use_bands"]]),
    ("mic-limits", [["mic", -30], ["mic", 5]]),
]


# ---- the other devices page ----


class Gear(FakeGearDevices):
    """The tests' devices, plus a few more kinds of support, a status to read, and failures on demand."""

    def __init__(self):
        super().__init__()
        self.found += [
            {"id": "1038:1630", "product": "SteelSeries Apex Pro TKL Wireless", "name": "Apex Pro TKL Wireless",
             "kind": "keyboard", "part": "dongle", "support": "tested"},
            {"id": "1038:2202", "product": "Arctis Nova 7", "name": "Arctis Nova 7", "kind": "headset", "part": "base station",
             "support": "experimental"},
            {"id": "1038:12e0", "product": "Arctis Nova Pro Wireless", "name": "Arctis Nova Pro", "kind": "headset",
             "part": "headset", "support": "paired", "tools": ["Arctis Nova Pro base station"]},
            {"id": "1038:12e1", "product": None, "name": "Arctis Nova Pro", "kind": "headset", "part": "headset",
             "support": "paired"},
            {"id": "1038:1858", "product": "SteelSeries Aerox 9 Wireless", "name": "Aerox 9 Wireless", "kind": "mouse",
             "part": "device", "support": "full"},
            {"id": "1038:1859", "product": "Arctis 9 dongle", "name": None, "kind": "headset", "part": "dongle",
             "support": "part of a supported device"},
        ]
        self.report = {"status": {}, "battery": {"percent": 70, "charging": True}, "firmware": "1.2"}
        self.fail = None

    def failing(self):
        if self.fail:
            raise gui.gear.GearError(self.fail)

    def status(self, pid):
        self.failing()
        return self.report

    def set(self, pid, name, value):
        self.failing()
        super().set(pid, name, value)

    def save(self, pid):
        self.failing()
        super().save(pid)

    def report_url(self, device):
        self.failing()
        return super().report_url(device)


def widget_view(w):
    if isinstance(w, QLabel):
        return ["title" if w.objectName() == "title" else "label", w.text()]
    if isinstance(w, QPushButton):
        return ["button", w.text(), w.objectName() == "primary", w.isEnabled()]
    if isinstance(w, QComboBox):
        return ["combo", w.isEditable(), w.currentText(), [w.itemText(i) for i in range(w.count())]]
    if isinstance(w, QSpinBox):
        return ["spin", w.value(), w.minimum(), w.maximum(), w.singleStep()]
    if isinstance(w, QLineEdit):
        return ["edit", w.text(), w.placeholderText()]
    return [type(w).__name__]


def shown_children(page, frame):
    return [w for w in frame.findChildren(QWidget, options=Qt.FindDirectChildrenOnly) if w.isVisibleTo(page)]


def devices_view(page):
    return {
        "list": [widget_view(w) for w in shown_children(page, page.list_panel)],
        "current": page.current["id"] if page.current else None, "inputs": list(page.inputs),
        "detail": [widget_view(w) for w in shown_children(page, page.detail)], "status": status(page.status),
    }


def detail_button(page, text):
    return next(w for w in shown_children(page, page.detail) if isinstance(w, QPushButton) and w.text() == text)


def list_button(page, index):
    return [w for w in shown_children(page, page.list_panel) if isinstance(w, QPushButton)][index]


def set_input(page, name, value):
    widget = page.inputs[name]
    if isinstance(widget, QSpinBox):
        widget.setValue(value)
    elif isinstance(widget, QComboBox):
        widget.setCurrentText(value)
    else:
        widget.setText(value)


def apply_row(page, name):
    """Click the Set (or Do it) button on this setting's row of the grid, as the page numbers its rows."""
    grid = next(item.layout() for item in (page.detail.layout().itemAt(i) for i in range(page.detail.layout().count()))
                if item.layout() is not None and hasattr(item.layout(), "itemAtPosition"))
    family = page.covered[page.current["id"].split(":")[1]][0]
    row = list(family["settings"]).index(name)
    grid.itemAtPosition(row, 2).widget().click()


DEVICES_STEPS = {
    "refresh": lambda p, d: p.refresh(),
    "pick": lambda p, d, index: list_button(p, index).click(),
    "input": lambda p, d, name, value: set_input(p, name, value),
    "apply": lambda p, d, label: apply_row(p, label),
    "click": lambda p, d, text: detail_button(p, text).click(),
    "status": lambda p, d, report: setattr(d, "report", report),
    "fail": lambda p, d, message: setattr(d, "fail", message),
    "unplug": lambda p, d, index: d.found.pop(index),
    "browser": lambda p, d, works: setattr(p, "open_url", (lambda url: works)),
    "confirm": lambda p, d, answer: setattr(p, "confirm", (lambda *_: answer)),
}


def devices_page():
    device = Gear()
    page = gui.DevicesPage(device, Inline(), lambda *_: True, open_url=lambda url: True)
    device.data = {"found": device.found, "covered": device.covered, "remembered": {"1824": {"polling_rate": "500"}},
                   "report": device.report}
    return page, device


def devices_calls(device):
    calls, device.calls[:] = list(device.calls), []
    return plain([list(call) for call in calls])


DEVICES_CASES = [
    ("lists-what-is-plugged-in", []),
    ("rival-settings-from-its-definition", [["pick", 0], ["input", "polling_rate", "1000"], ["apply", "polling_rate"]]),
    ("every-setting-of-the-rival", [["pick", 0], ["input", "sensitivity", "400,800"], ["apply", "sensitivity"],
                                    ["input", "sensitivity", ""], ["apply", "sensitivity"]]),
    ("report-how-it-went", [["pick", 0], ["click", "Report how it went"]]),
    ("no-browser", [["browser", False], ["pick", 0], ["click", "Report how it went"]]),
    ("ask-for-an-unsupported-one", [["pick", 2], ["click", "Ask for it"]]),
    ("one-with-its-own-tab", [["pick", 1]]),
    ("paired-headsets", [["pick", 5], ["pick", 6]]),
    ("part-of-another", [["pick", 8]]),
    ("tried-on-a-real-one", [["pick", 3]]),
    ("headset-with-presets", [["pick", 4]]),
    ("read-status-and-save", [["pick", 0], ["click", "Read battery and status"], ["click", "Save to device"]]),
    ("save-asks-first", [["confirm", False], ["pick", 0], ["click", "Save to device"]]),
    ("status-in-every-shape", [["pick", 0],
                               ["status", {"status": {"connected": False, "battery": 40}}], ["click", "Read battery and status"],
                               ["status", {"status": {"battery": 40, "charging": True, "chat": 30, "game": 70}}],
                               ["click", "Read battery and status"],
                               ["status", {"status": {"left_battery": 80, "right_battery": 75}, "firmware": "2.0.1"}],
                               ["click", "Read battery and status"],
                               ["status", {"status": {}}], ["click", "Read battery and status"]]),
    ("failures-are-messages", [["fail", "The Rival 3 isn't plugged in, or its control interface isn't there."], ["pick", 0],
                               ["click", "Read battery and status"], ["input", "polling_rate", "125"],
                               ["apply", "polling_rate"], ["click", "Save to device"], ["click", "Report how it went"]]),
    ("look-again-keeps-the-pick", [["pick", 0], ["refresh"]]),
    ("unplugged-while-picked", [["pick", 0], ["unplug", 0], ["refresh"]]),
    ("nothing-plugged-in", [["unplug", 0], ["unplug", 0], ["unplug", 0], ["unplug", 0], ["unplug", 0], ["unplug", 0],
                            ["unplug", 0], ["unplug", 0], ["unplug", 0], ["refresh"]]),
]


# ---- the keyboard page ----


class Keyboard(FakeKeyboard):
    """The tests' keyboard, plus reports, failures on demand, and an answer for Save as new."""

    def __init__(self):
        super().__init__()
        self.fail, self.name = None, ("", False)

    def read(self):
        if self.fail:
            raise gui.KeyboardError(self.fail)
        return self.data

    def report(self, name):
        self.calls.append(("report", name))
        if self.fail:
            raise gui.KeyboardError(self.fail)
        return f"The {name} report."

    def __getattr__(self, name):
        if name in ("stream_command", "fail", "name"):
            raise AttributeError(name)

        def record(*args):
            if self.fail:
                raise gui.KeyboardError(self.fail)
            self.calls.append((name, *args))
        return record


class Oled:
    """apex-oledd: what's on the screen, and what it's asked to do."""

    def __init__(self, calls):
        self.calls, self.fail = calls, None
        self.state = {"ok": True, "fb": None, "source": "idle", "blanked": False, "blank_reason": None, "released": False,
                      "forced_mode": None}

    def frame(self):
        if self.fail:
            raise gui.KeyboardError(self.fail)
        return self.state

    def set_mode(self, mode):
        self.calls.append(("oled", "mode", mode))

    def toggle_power(self):
        self.calls.append(("oled", "power"))

    def show_message(self, text):
        self.calls.append(("oled", "message", text))


class KeyboardRig:
    def __init__(self):
        self.keyboard = Keyboard()
        self.oled = Oled(self.keyboard.calls)

    @property
    def data(self):
        return {"keyboard": self.keyboard.data, "oled": self.oled.state}


def keyboard_page():
    rig = KeyboardRig()
    page = gui.KeyboardPage(rig.keyboard, Inline(), lambda *_: True, oled=rig.oled)
    page.ask_name = lambda: rig.keyboard.name
    return page, rig


def keyboard_calls(rig):
    calls, rig.keyboard.calls[:] = list(rig.keyboard.calls), []
    return plain([list(call) for call in calls])


def shown_widgets(page, layout):
    """The widgets in a layout, rows included, that aren't hidden."""
    out = []
    for i in range(layout.count()):
        item = layout.itemAt(i)
        if item.widget() and item.widget().isVisibleTo(page):
            out.append(item.widget())
        elif item.layout():
            out += shown_widgets(page, item.layout())
    return out


def keyboard_view(page):
    caps = {name: [cap.detail, cap.fill, cap.marked, cap.isChecked(), cap.inert, cap.toolTip(), cap.live_mm, cap.fires_at]
            for name, cap in page.caps.items()}
    picker = page.bind_picker
    return {
        "connection": page.connection.text(), "firmware": page.firmware.text(), "retry": not page.retry.isHidden(),
        "content": page.content.isEnabled(), "save": page.save_button.isEnabled(), "status": status(page.status),
        "caps": caps, "selection": page.selection_label.text(), "set_depth": [page.set_depth.text(), page.set_depth.isEnabled()],
        "rapid": [page.rapid_on.isEnabled(), page.rapid_off.isEnabled(), page.rapid_distance.value()],
        "depth": [page.depth.value(), page.depth_label.text()],
        "rapid_tap": [page.rapid_tap.isChecked(), page.rapid_tap.isEnabled(), page.rapid_tap.toolTip(), page.rapid_tap_set.isEnabled(),
                      page.rapid_pairs.text()],
        "report": page.report.text(), "mode": page.mode,
        "bindings_mode": [page.mode_buttons["bindings"].isEnabled(), page.mode_buttons["bindings"].toolTip()],
        "bind": [page.bind_title.text(), page.bind_layer.currentIndex(), page.bind_other.currentIndex(), page.deep_row.isVisibleTo(page),
                 page.deep_depth.currentIndex(), page.deep_set.isEnabled(), page.bind_apply.isEnabled(), page.bind_reset.isEnabled(),
                 page.bind_note.text(), page.bind_undo.isEnabled()],
        "bind_picker": [picker.kind.currentData(), picker.keys_edit.currentText(), picker.mouse_number.currentData(),
                        picker.media_key.currentData()],
        "changed": [page.changed_title.text(), [[w.text(), w.toolTip()] for w in shown_widgets(page, page.changed_list)]],
        "ss_color": page.ss_color.color,
        "effect": [page.effect.currentIndex(), page.effect_color.color, page.effect_color.isEnabled()],
        "features": {name: box.isChecked() for name, box in page.feature_boxes.items()},
        "jobs": [page.jobs_label.text(), page.jobs_label.isVisibleTo(page),
                 [[w.text(), w.toolTip()] for w in shown_widgets(page, page.turn_off)]],
        "presets": combo(page.preset),
        "shortcut": [page.shortcut_key.text(), page.shortcut_kind.currentIndex(), page.shortcut_value.text(),
                     page.shortcut_value.placeholderText(), page.shortcut_value.isVisibleTo(page), page.shortcut_save.isEnabled(),
                     page.shortcut_remove.isEnabled(), page.shortcut_list.text()],
        "screen": [page.screen_state.text(), page.screen_mode.currentIndex(), page.screen_power.text(), page.screen_mode.isEnabled(),
                   page.screen_fb],
        "controller": [page.controller_on, plain(page.controller_config)],
    }


def cap_center(page, name):
    r = page.caps[name].geometry()
    return [r.center().x(), r.center().y()]


def drag(page, points):
    """A left-button drag on the plate through these points: key names (their centres) or [x, y]."""
    at = [cap_center(page, p) if isinstance(p, str) else p for p in points]
    page.plate.begin_drag(QPoint(*at[0]))
    for x, y in at[1:]:
        page.plate.continue_drag(QPoint(x, y))
    page.plate.end_drag()


def change(device, changes):
    device.data = {**device.data, **changes}


KEYBOARD_STEPS = {
    "refresh": lambda p, r: p.refresh(),
    "retry": lambda p, r: p.retry.click(),
    "data": lambda p, r, changes: change(r.keyboard, changes),
    "info": lambda p, r, changes: change(r.keyboard, {"info": {**r.keyboard.data["info"], **changes}}),
    "fail": lambda p, r, message: setattr(r.keyboard, "fail", message),
    "confirm": lambda p, r, answer: setattr(p, "confirm", (lambda *_: answer)),
    "name": lambda p, r, text, ok: setattr(r.keyboard, "name", (text, ok)),
    "pick": lambda p, r, names: p.pick(names),
    "cap": lambda p, r, name: p.caps[name].click(),
    "drag": lambda p, r, points: drag(p, points),
    "depth": lambda p, r, index: p.depth.setValue(index),
    "set_depth": lambda p, r: p.set_depth.click(),
    "rapid_distance": lambda p, r, mm: p.rapid_distance.setValue(mm),
    "rapid_on": lambda p, r: p.rapid_on.click(),
    "rapid_off": lambda p, r: p.rapid_off.click(),
    "rapid_tap": lambda p, r: p.rapid_tap.click(),
    "rapid_pairs": lambda p, r, text: p.rapid_pairs.setText(text),
    "rapid_tap_set": lambda p, r: p.rapid_tap_set.click(),
    "report": lambda p, r, name: p.show_report(name),
    "mode": lambda p, r, mode: p.mode_buttons[mode].click(),
    "layer": lambda p, r, layer: pick_data(p.bind_layer, layer),
    "other": lambda p, r, name: (pick_data(p.bind_other, name), p.bind_other.activated.emit(p.bind_other.currentIndex())),
    "kind": lambda p, r, kind: pick_data(p.bind_picker.kind, kind),
    "keys": lambda p, r, text: p.bind_picker.keys_edit.setCurrentText(text),
    "media": lambda p, r, value: pick_data(p.bind_picker.media_key, value),
    "bind_apply": lambda p, r: p.bind_apply.click(),
    "bind_reset": lambda p, r: p.bind_reset.click(),
    "deep_depth": lambda p, r, mm: pick_data(p.deep_depth, mm),
    "deep_set": lambda p, r: p.deep_set.click(),
    "bind_undo": lambda p, r: p.bind_undo.click(),
    "remove_binding": lambda p, r, text: next(w for w in shown_widgets(p, p.changed_list) if w.toolTip() and text in w.toolTip()).click(),
    "ss_lights": lambda p, r: p.ss_lights.click(),
    "ss_color": lambda p, r, color: swatch(p.ss_color, color),
    "effect": lambda p, r, index: p.effect.setCurrentIndex(index),
    "effect_color": lambda p, r, color: swatch(p.effect_color, color),
    "apply_effect": lambda p, r: next(b for b in p.findChildren(QPushButton) if b.text() == "Use this lighting").click(),
    "feature": lambda p, r, name: p.feature_boxes[name].click(),
    "stop_job": lambda p, r, name: next(w for w in shown_widgets(p, p.turn_off) if w.text() == f"Turn off {name}").click(),
    "preset": lambda p, r, name: p.preset.setCurrentText(name),
    "use_preset": lambda p, r: next(b for b in p.findChildren(QPushButton) if b.text() == "Use").click(),
    "save_preset": lambda p, r: next(b for b in p.findChildren(QPushButton) if b.text() == "Save as new").click(),
    "delete_preset": lambda p, r: next(b for b in p.findChildren(QPushButton) if b.text() == "Delete").click(),
    "shortcut_kind": lambda p, r, index: p.shortcut_kind.setCurrentIndex(index),
    "shortcut_value": lambda p, r, text: p.shortcut_value.setText(text),
    "shortcut_save": lambda p, r: p.shortcut_save.click(),
    "shortcut_remove": lambda p, r: p.shortcut_remove.click(),
    "oled": lambda p, r, changes: r.oled.state.update(changes),
    "oled_fail": lambda p, r, message: setattr(r.oled, "fail", message),
    "poll_screen": lambda p, r: p.poll_screen(),
    "screen_mode": lambda p, r, mode: (pick_data(p.screen_mode, mode), p.screen_mode.activated.emit(p.screen_mode.currentIndex())),
    "screen_power": lambda p, r: p.screen_power.click(),
    "screen_text": lambda p, r, text: p.screen_text.setText(text),
    "screen_send": lambda p, r: p.screen_send.click(),
    "depths": lambda p, r, depths: p.show_depths(depths),
    "save": lambda p, r: p.save_button.click(),
}

FULL_FB = base64.b64encode(bytes(range(256)) * 2 + bytes(128)).decode()
KEYBOARD_CASES = [
    ("loads", []),
    ("set-actuation", [["pick", ["W", "A", "S", "D"]], ["depth", 12], ["set_depth"]]),
    ("nothing-picked", [["pick", []], ["set_depth"], ["rapid_on"]]),
    ("all-and-none", [["pick", None], ["pick", []]]),
    ("one-key-shows-its-own-depth", [["cap", "J"], ["cap", "J"], ["cap", "SPACE"], ["cap", "W"]]),
    ("keys-without-sensors-cant-be-picked", [["cap", "ESC"], ["cap", "UP"], ["cap", "KP5"]]),
    ("rapid-trigger", [["pick", ["W", "S"]], ["rapid_distance", 0.35], ["rapid_on"], ["rapid_off"]]),
    ("rapid-distance-shown-for-a-pick", [["pick", ["W", "A"]], ["rapid_distance", 0.9], ["pick", ["J"]]]),
    ("rapid-tap", [["rapid_pairs", "A/D, W/S:first"], ["rapid_tap_set"], ["rapid_tap"], ["rapid_pairs", ""], ["rapid_tap"]]),
    ("rapid-tap-waits-for-a-newer-daemon", [["info", {"rapid_tap": None}], ["refresh"]]),
    ("rapid-tap-pairs-come-from-the-keyboard", [["info", {"rapid_tap": {"on": False, "pairs": [
        {"a": "Q", "b": "E", "mode": "first"}, {"a": "Z", "b": "C", "mode": "neither"}]}}], ["refresh"]]),
    ("lighting-shows-whats-running", [["data", {"jobs": [{"name": "lights", "on": True, "command": "lights --effect ripple",
                                                          "age": "1 min"}]}], ["refresh"]]),
    ("lighting-with-a-colour", [["data", {"jobs": [{"name": "lights", "on": True, "command": "lights --color 00FF80",
                                                    "age": "1 min"}]}], ["refresh"]]),
    ("no-lights-job", [["data", {"jobs": []}], ["refresh"]]),
    ("effects", [["effect", 3], ["apply_effect"], ["effect", 1], ["effect_color", "123456"], ["apply_effect"], ["effect", 2],
                 ["apply_effect"], ["effect", 0], ["apply_effect"]]),
    ("features", [["feature", "oled"], ["feature", "oled"]]),
    ("feature-state-from-the-daemon", [["data", {"jobs": [{"name": "oled", "on": True, "command": "oled", "age": "2 min"},
                                                          {"name": "input", "on": True, "command": "map", "age": "2 min"}]}],
                                       ["refresh"]]),
    ("turn-off-a-job", [["stop_job", "recording"]]),
    ("presets", [["preset", "typing"], ["use_preset"], ["name", " evening ", True], ["save_preset"], ["name", "x", False],
                 ["save_preset"], ["name", "  ", True], ["save_preset"]]),
    ("delete-asks-first", [["confirm", False], ["delete_preset"], ["confirm", True], ["delete_preset"]]),
    ("preset-kept-across-a-reload", [["preset", "typing"], ["refresh"], ["data", {"presets": ["gaming"]}], ["refresh"]]),
    ("save-asks-first", [["confirm", False], ["save"], ["confirm", True], ["save"]]),
    ("keys-fill-as-you-press", [["depths", {"F": 3.2, "J": 0.7}], ["depths", {"J": 2.0}], ["depths", {}]]),
    ("pressing-ignores-unknown-and-inert-keys", [["depths", {"ESC": 1.0, "NOPE": 2.0, "W": 0.5}]]),
    ("reports", [["report", "health"], ["report", "profile"], ["fail", "apex-analog: keyboard not found"], ["report", "health"]]),
    ("keyboard-gone-then-back", [["fail", "apex-analog: keyboard not found"], ["refresh"], ["fail", None], ["retry"]]),
    ("a-write-fails", [["pick", ["W"]], ["fail", "Refused: not that depth."], ["set_depth"]]),
    ("experimental-model", [["info", {"model": "Apex Pro TKL", "changes": "experimental"}], ["refresh"]]),
    ("shortcuts", [["cap", "J"], ["shortcut_value", "ctrl+c"], ["shortcut_save"], ["shortcut_kind", 1], ["shortcut_value", "hi"],
                   ["shortcut_save"], ["shortcut_kind", 2], ["shortcut_value", ""], ["shortcut_save"], ["shortcut_kind", 3],
                   ["shortcut_save"]]),
    ("shortcut-needs-one-free-key", [["pick", ["J", "K"]], ["pick", ["Q"]], ["pick", ["LGUI"]], ["pick", ["SS"]]]),
    ("existing-shortcuts", [["data", {"shortcuts": {"J": "macro:ss-j", "SS": "volume+", ",": "run:firefox"}}], ["refresh"],
                            ["pick", ["J"]], ["shortcut_remove"], ["pick", [","]], ["shortcut_kind", 2], ["shortcut_value", "kitty"],
                            ["shortcut_save"]]),
    ("drag-across-keys", [["drag", ["Q", "T"]]]),
    ("fast-drag-doesnt-skip-keys", [["drag", ["Z", "M"]]]),
    ("drag-from-a-picked-key-unpicks", [["pick", ["Q", "W", "E", "R"]], ["drag", ["Q", "E"]]]),
    ("box-from-an-empty-spot", [["drag", [[60, 10], "D"]]]),
    ("box-keeps-earlier-picks-and-shrinks", [["pick", ["SPACE"]], ["drag", [[60, 10], "F", "W"]]]),
    ("press-on-an-empty-spot", [["pick", ["J"]], ["drag", [[60, 10]]]]),
    ("bindings", [["mode", "bindings"], ["cap", "CAPS"], ["layer", "ss"], ["cap", "CAPS"], ["cap", "J"], ["layer", "deep"],
                  ["cap", "J"], ["cap", "W"], ["mode", "actuation"]]),
    ("bind-a-key", [["mode", "bindings"], ["cap", "K"], ["kind", "media"], ["media", "media:next"], ["bind_apply"],
                    ["kind", "keys"], ["keys", ""], ["bind_apply"], ["bind_reset"]]),
    ("steelseries-key-while-held", [["mode", "bindings"], ["cap", "SS"], ["layer", "ss"]]),
    ("controls-off-the-plate", [["mode", "bindings"], ["other", "WHEEL_UP"], ["kind", "keys"], ["keys", "f13"], ["bind_apply"],
                                ["other", "MEDIA_BUTTON"], ["layer", "deep"], ["other", None]]),
    ("your-bindings-and-remove", [["mode", "bindings"], ["remove_binding", "Caps"], ["layer", "ss"], ["remove_binding", "J"]]),
    ("ss-lights", [["mode", "bindings"], ["ss_lights"], ["ss_color", "00ff00"]]),
    ("undo-bindings", [["mode", "bindings"], ["data", {"bindings": {**screenshots.sample_bindings(), "layers": {
        **screenshots.sample_bindings()["layers"], "base": {**screenshots.sample_bindings()["layers"]["base"],
                                                          "K": {"action": "f13", "raw": "5168000000", "default": False}}}}}],
                       ["refresh"], ["bind_undo"]]),
    ("deeper-press", [["mode", "bindings"], ["layer", "deep"], ["cap", "W"], ["deep_depth", 2.0], ["deep_set"], ["cap", "A"],
                      ["deep_depth", 0.0], ["deep_set"]]),
    ("older-apex-analog-hides-bindings", [["mode", "bindings"], ["data", {"bindings": None}], ["refresh"]]),
    ("screen", [["oled", {"fb": FULL_FB}], ["poll_screen"], ["oled", {"forced_mode": "lyrics"}], ["poll_screen"],
                ["oled", {"forced_mode": None, "blanked": True, "blank_reason": "manual"}], ["poll_screen"],
                ["oled", {"blank_reason": "away"}], ["poll_screen"], ["oled", {"blanked": False, "released": True}],
                ["poll_screen"], ["oled", {"released": False, "source": None}], ["poll_screen"]]),
    ("screen-controls", [["poll_screen"], ["screen_mode", "game"], ["screen_power"], ["screen_text", "  hello  "],
                         ["screen_send"], ["screen_text", "   "], ["screen_send"]]),
    ("screen-daemon-too-old", [["oled", {"ok": False, "source": "lyrics"}], ["poll_screen"]]),
    ("screen-gone", [["oled", {"fb": FULL_FB}], ["poll_screen"], ["oled_fail", "apex-oledd isn't running, so the screen can't be reached."],
                     ["poll_screen"], ["oled_fail", None], ["poll_screen"]]),
]


# ---- the controller window ----


def pad_view(w):
    return {
        "state": w.state.text(), "run": [w.run_button.text(), w.run_button.isEnabled()], "picked": w.picked_label.text(),
        "roles": [w.role_buttons[0].isEnabled(), w.own_axis.isEnabled(), w.shared_axis.isEnabled(), w.type_again.isEnabled()],
        "caps": {name: [cap.detail, cap.marked, cap.isChecked(), cap.inert, cap.toolTip()] for name, cap in w.caps.items()},
        "table": [[w.table.item(r, 0).text(), w.table.item(r, 1).text()] for r in range(w.table.rowCount())],
        "toggle": w.toggle.currentIndex(), "colors": [w.on_color.color, w.off_color.color],
        "numbers": [w.deadzone.value(), w.full.value(), w.curve.value()], "type_too": w.type_too.isChecked(),
        "rules": w.rules.toPlainText(), "status": status(w.status),
    }


def controller_view(page):
    w = page.controller_window
    return {"open": w is not None, "window": pad_view(w) if w else None, "status": status(page.status),
            "controller": [page.controller_on, plain(page.controller_config)]}


def pad_pick(page, names):
    for name, cap in page.controller_window.caps.items():
        if not cap.inert:
            cap.setChecked(name in names)
    page.controller_window.selection_changed()


def pad_role(page, out):
    w = page.controller_window
    button = next(b for b in w.role_buttons if b.toolTip().startswith(f"The picked keys act as {gui.controller_label(out)}"))
    button.click()


def pad_remove(page, key):
    w = page.controller_window
    row = next(r for r in range(w.table.rowCount()) if w.table.item(r, 0).data(Qt.UserRole) == key)
    w.table.cellWidget(row, 2).click()


def pad_button(page, text):
    next(b for b in page.controller_window.findChildren(QPushButton) if b.text() == text).click()


CONTROLLER_STEPS = {
    "open": lambda p, r: p.open_controller(),
    "data": lambda p, r, changes: change(r.keyboard, changes),
    "refresh": lambda p, r: p.refresh(),
    "fail": lambda p, r, message: setattr(r.keyboard, "fail", message),
    "pick": lambda p, r, names: pad_pick(p, names),
    "role": lambda p, r, out: pad_role(p, out),
    "own_axis": lambda p, r: p.controller_window.own_axis.click(),
    "shared_axis": lambda p, r: p.controller_window.shared_axis.click(),
    "type_again": lambda p, r: p.controller_window.type_again.click(),
    "remove": lambda p, r, key: pad_remove(p, key),
    "quick": lambda p, r, name: pad_button(p, name),
    "toggle": lambda p, r, key: pick_data(p.controller_window.toggle, key),
    "on_color": lambda p, r, color: p.controller_window.on_color.set_color(color),
    "off_color": lambda p, r, color: p.controller_window.off_color.set_color(color),
    "deadzone": lambda p, r, v: p.controller_window.deadzone.setValue(v),
    "full": lambda p, r, v: p.controller_window.full.setValue(v),
    "curve": lambda p, r, v: p.controller_window.curve.setValue(v),
    "type_too": lambda p, r, on: p.controller_window.type_too.setChecked(on),
    "use_settings": lambda p, r: pad_button(p, "Use these settings"),
    "rules": lambda p, r, text: p.controller_window.rules.setPlainText(text),
    "apply_rules": lambda p, r: pad_button(p, "Use these rules"),
    "run": lambda p, r: p.controller_window.run_button.click(),
}
RUNNING = [{"name": "input", "on": True, "command": "map", "age": "1 min"}]
CONTROLLER_CASES = [
    ("opens", [["open"]]),
    ("a-key-as-a-stick", [["open"], ["pick", ["W"]], ["role", "ly-"], ["remove", "W"]]),
    ("every-role", [["open"], ["pick", ["W", "A"]], ["role", "lt"], ["pick", ["Q"]], ["role", "a"], ["pick", ["E"]],
                    ["role", "dpad-left"], ["pick", ["R"]], ["role", "guide"]]),
    ("quick-setups", [["open"], ["quick", "W A S D as the left stick"], ["quick", "W A S D for driving"],
                      ["quick", "Every key its own axis"], ["quick", "Clear all"]]),
    ("every-key-with-a-toggle", [["open"], ["toggle", "G"], ["quick", "Every key its own axis"]]),
    ("an-axis-each", [["open"], ["pick", ["J", "K"]], ["own_axis"], ["pick", ["L", "J"]], ["own_axis"]]),
    ("two-keys-one-axis", [["open"], ["pick", ["LSHIFT"]], ["pick", ["LSHIFT", "LCTRL"]], ["shared_axis"]]),
    ("type-again", [["open"], ["quick", "W A S D as the left stick"], ["pick", ["W", "J"]], ["type_again"]]),
    ("settings-and-rules", [["open"], ["toggle", "G"], ["deadzone", 0.5], ["curve", 1.55], ["type_too", True],
                            ["rules", "W=rt  # gas\nS=lt\nlshift=axis:3+\nLCTRL=axis:3-\n\n`=a"], ["apply_rules"]]),
    ("bad-rules", [["open"], ["rules", "W=ly-\nQQ=lt"], ["apply_rules"], ["rules", "W=nonsense"], ["apply_rules"],
                   ["rules", "W=axis:2\nS=axis:2+"], ["apply_rules"], ["rules", "W ly-"], ["apply_rules"],
                   ["rules", "W=axis:65"], ["apply_rules"]]),
    ("toggle-cant-be-on-the-controller", [["open"], ["quick", "W A S D as the left stick"], ["toggle", "W"],
                                          ["use_settings"]]),
    ("axes-must-reach-deeper", [["open"], ["quick", "W A S D as the left stick"], ["deadzone", 3.6], ["full", 3.5],
                                ["use_settings"], ["full", 3.9], ["on_color", "123456"], ["use_settings"]]),
    ("start-and-stop", [["open"], ["run"], ["quick", "W A S D as the left stick"], ["run"], ["data", {"jobs": RUNNING}],
                        ["refresh"], ["refresh"], ["run"]]),
    ("running-with-a-toggle", [["data", {"jobs": RUNNING, "controller": {**gui.CONTROLLER_DEFAULTS, "keys": {"W": "ly-"},
                                                                         "toggle": "J"}}], ["refresh"], ["open"]]),
    ("a-kept-setup", [["data", {"controller": {**gui.CONTROLLER_DEFAULTS, "keys": {"W": "ly-", "S": "axis:2-", ",": "a"},
                                               "deadzone": 0.4, "type_too": True, "toggle_off": "0000ff"}}],
                      ["refresh"], ["open"]]),
    ("failures-are-messages", [["open"], ["fail", "apex-analog: keyboard not found"], ["quick", "Clear all"],
                               ["data", {"jobs": RUNNING}]]),
]


# ---- apex-analog, as the app runs it ----

LOG = 'printf \'%s\\037\' "$@" >> "$0.log"; printf \'\\n\' >> "$0.log"\n'
SCRIPTS = {
    "works": "#!/bin/sh\n" + LOG + """case "$1" in
info) echo '{"firmware": "0416", "model": "Apex Pro Gen 3", "keys": {"W": {"press": 1.08, "release": 1.0, "mode": 2}}}';;
status) printf 'Daemon running.\\nlights     on      lights --keep  (135 min)\\ninput      off     map W=ly-  (2 min)\\nodd line\\n';;
preset) [ "$2" = list ] && printf 'gaming\\n\\n  typing  \\n';;
shortcut) [ "$2" = list ] && echo '{"J": "macro:ss-j", "SS": "volume+"}';;
bindings) echo '{"layer_key": "SS", "layers": {"base": {"K": {"action": "k", "raw": "0e", "default": true}, "A": {"action": "b", "raw": "05", "default": false}}}}';;
profile) printf '6909 presses.\\nTry 1.4 mm.\\n\\nkey  presses\\nSPACE 1406\\n';;
esac
exit 0
""",
    "old": "#!/bin/sh\n" + LOG + """case "$1" in
info) echo '{"firmware": "0416", "keys": {}}';;
status) echo 'Daemon running.';;
shortcut|bindings) echo "apex-analog: unknown command $1" >&2; exit 2;;
esac
""",
    "fails": "#!/bin/sh\n" + LOG + "echo 'apex-analog: keyboard not found' >&2\nexit 1\n",
    "quiet": "#!/bin/sh\n" + LOG + "exit 3\n",
    "chatty": "#!/bin/sh\n" + LOG + "echo 'first line'\necho 'the last line'\nexit 2\n",
}
CONFIG = {"keys": {"W": "ly-", ",": "axis:2+", "`": "a"}, "toggle": "J", "toggle_on": "00ff00", "toggle_off": "ff0000",
          "deadzone": 0.3, "full": 3.5, "curve": 1.25, "type_too": True}
COMMANDS = [
    ("works", ["read"]), ("old", ["read"]), ("fails", ["read"]),
    ("works", ["set_actuation", ["W", ","], 1.4]), ("works", ["set_actuation", ["`", "1"], 0.1]),
    ("works", ["set_rapid", ["W"], False, None]), ("works", ["set_rapid", ["W", "A"], True, 0.3]),
    ("works", ["set_rapid", ["W"], True, 0.0]), ("works", ["set_rapid_tap", True, ["A/D", "W/S:first"]]),
    ("works", ["set_rapid_tap", False, []]), ("works", ["set_deep", ["W", ","], 3.0]), ("works", ["set_deep", ["W"], 0.0]),
    ("works", ["bind", ["`", "CAPS"], "esc", "base"]),
    ("works", ["restore_bindings", [["K", "none", "ss"], ["WHEEL_UP", "media:volume-up", "base"]]]),
    ("works", ["sync_ss_lights"]), ("works", ["set_ss_light_color", "00ff00"]),
    ("works", ["add_shortcut", "J", "keys", "ctrl+c"]), ("works", ["add_shortcut", ",", "text", "hi there"]),
    ("works", ["add_shortcut", "K", "command", "firefox --new-window"]), ("works", ["add_shortcut", "SS", "volume+", ""]),
    ("works", ["remove_shortcut", ";"]), ("works", ["lights", None, None]), ("works", ["lights", ["lights", "--keep"], "ffffff"]),
    ("works", ["lights", ["lights", "--effect", "ripple"], None]), ("works", ["start", "oled"]), ("works", ["stop", "map"]),
    ("works", ["use_preset", "gaming"]), ("works", ["save_preset", "new one"]), ("works", ["delete_preset", "x"]),
    ("works", ["save"]), ("works", ["report", "profile"]), ("works", ["set_controller", CONFIG, True]),
    ("works", ["set_controller", {**CONFIG, "toggle": None, "type_too": False}, True]),
    ("works", ["set_controller", CONFIG, False]), ("works", ["set_controller", {**CONFIG, "keys": {}}, True]),
    ("fails", ["set_actuation", ["W"], 1.0]), ("quiet", ["stop", "lights"]), ("chatty", ["save"]), ("missing", ["start", "oled"]),
]


def command_case(script, call):
    folder = tempfile.mkdtemp(prefix="steelmc-commands-")
    exe = os.path.join(folder, "apex-analog")
    if script != "missing":
        with open(exe, "w") as f:
            f.write(SCRIPTS[script])
        os.chmod(exe, 0o755)
    device = gui.KeyboardDevice(exe)
    with mock.patch.dict(os.environ, {"XDG_CONFIG_HOME": folder}):
        try:
            value = getattr(device, call[0])(*call[1:])
            result = {"ok": plain(value) if value is not None else ""}
        except gui.KeyboardError as e:
            result = {"error": str(e)}
    log = []
    if os.path.exists(exe + ".log"):
        with open(exe + ".log") as f:
            log = [line.split("\x1f")[:-1] for line in f.read().splitlines()]
    shutil.rmtree(folder)
    return {"script": script, "call": call, "ran": log, "result": result}


# ---- the update bar ----


class Updates:
    """What the bar's check finds, and what the bar asks for: Not now for a version, or steelmc-update started."""

    def __init__(self):
        self.found, self.calls, self.data = None, [], {}

    def check(self):
        return self.found

    def dismiss(self, version):
        self.calls.append(["dismiss", version])


class Process:
    """Stands in for the QProcess that runs steelmc-update: it records how it was started, and finishes only when a
    step says so."""

    class Signal:
        def connect(self, slot):
            pass

    def __init__(self, bar):
        self.bar, self.finished, self.errorOccurred = bar, Process.Signal(), Process.Signal()

    def start(self, program, args):
        self.bar.updates.calls.append(["start", list(args[1:])])


def bar_view(bar):
    return {"shown": not bar.isHidden(), "text": bar.text.text(),
            "update": [not bar.update_button.isHidden(), bar.update_button.isEnabled()], "later": bar.later.text()}


def bar_page():
    updates = Updates()
    window = QWidget()  # as in the app: inside the window, not a window of its own
    bar = gui.UpdateBar(check=updates.check, dismiss=updates.dismiss, parent=window)
    bar.updates, bar.window = updates, window
    return bar, updates


def bar_calls(updates):
    calls, updates.calls[:] = list(updates.calls), []
    return calls


BAR_STEPS = {
    "found": lambda b, u, version: setattr(u, "found", version),
    "look": lambda b, u: b.look(Inline()),
    "not_now": lambda b, u: b.later.click(),
    "update": lambda b, u: b.update_button.click(),
    "finished": lambda b, u, code: b.finished(code),
}
BAR_CASES = [
    ("quiet-until-there-is-one", [["look"], ["found", "9.9.9"], ["look"]]),
    ("not-now-hides-it", [["found", "1.2.0"], ["look"], ["not_now"]]),
    ("not-now-before-anything-was-offered", [["not_now"]]),
    ("update-works", [["found", "1.2.0"], ["look"], ["update"], ["finished", 0], ["not_now"]]),
    ("update-fails-and-can-be-tried-again", [["found", "1.2.0"], ["look"], ["update"], ["finished", 1], ["update"],
                                             ["finished", 0]]),
]


# ---- running the cases ----


def diff(before, after):
    """What changed: whole values, except tables of the same entries (the keycaps, the controller window), which keep
    only their changed entries, and so on inside them."""
    out = {}
    for key, value in after.items():
        old = before.get(key)
        if old == value:
            continue
        if isinstance(old, dict) and isinstance(value, dict) and old.keys() == value.keys() and key in NESTED:
            value = diff(old, value)
        out[key] = value
    return out


NESTED = {"caps", "features", "window"}


def record(cases, make, steps, view, calls, start=lambda page: page.refresh()):
    """{"device": what the fake device starts with, "start": what the page shows once it has, "cases": [...]}, each
    step's view only what changed. `start` is what the window does first."""
    out, first = [], None
    for name, script in cases:
        page, device = make()
        start(page)
        shown = view(page)
        first = shown if first is None else first
        record_steps = [{"calls": calls(device), "view": diff(first, shown)}]
        for step in script:
            steps[step[0]](page, device, *step[1:])
            now = view(page)
            record_steps.append({"step": step, "calls": calls(device), "view": diff(shown, now)})
            shown = now
        out.append({"name": name, "steps": record_steps})
    return {"device": plain(make()[1].data), "start": first, "cases": out}


def save(name, recording):
    with open(os.path.join(HERE, "tests", name), "w") as f:
        json.dump(recording, f, indent=1)
        f.write("\n")
    print(f"{name}: {len(recording['cases'])} cases")


if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "tests"), exist_ok=True)
    save("mouse.json", record(MOUSE_CASES, mouse_page, MOUSE_STEPS, mouse_view, mouse_calls))
    save("headset.json", record(HEADSET_CASES, headset_page, HEADSET_STEPS, headset_view, headset_calls))
    save("devices.json", record(DEVICES_CASES, devices_page, DEVICES_STEPS, devices_view, devices_calls))
    save("keyboard.json", record(KEYBOARD_CASES, keyboard_page, KEYBOARD_STEPS, keyboard_view, keyboard_calls))
    save("controller.json", record(CONTROLLER_CASES, keyboard_page, CONTROLLER_STEPS, controller_view, keyboard_calls))
    with open(os.path.join(HERE, "tests", "commands.json"), "w") as f:
        json.dump({"scripts": SCRIPTS, "cases": [command_case(script, call) for script, call in COMMANDS]}, f, indent=1)
        f.write("\n")
    print(f"commands.json: {len(COMMANDS)} cases")
    with mock.patch.object(gui, "QProcess", Process):
        save("update_bar.json", record(BAR_CASES, bar_page, BAR_STEPS, bar_view, bar_calls, start=lambda bar: None))
