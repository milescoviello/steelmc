#!/bin/bash
# The hardware-independent tests CI runs, one tool at a time. No SteelSeries device needed.
# The GUI test needs PySide6 and apex-oled's needs Pillow; each is skipped with a note when missing.
set -euo pipefail
cd "$(dirname "$0")"
# An API on its way out fails here, before a Python release removes it.
export PYTHONWARNINGS=error::DeprecationWarning
(cd apex-analog && python3 -m unittest -q)
(cd aerox && python3 test_aerox.py)
(cd arctis && python3 test_arctis.py)
(cd devices && python3 test_devices.py && python3 test_gear.py)
(cd update && python3 test_update.py)
if python3 -c 'import PIL' 2>/dev/null; then (cd apex-oled && python3 apex-oled-test); else echo "check: Pillow missing, apex-oled skipped"; fi
if python3 -c 'import PySide6' 2>/dev/null; then (cd gui && QT_QPA_PLATFORM=offscreen python3 -X faulthandler test_gui.py); else echo "check: PySide6 missing, gui skipped"; fi
echo "check: ok"
