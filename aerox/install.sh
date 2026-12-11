#!/bin/sh
# Build aerox, put it on your PATH and make sure it can reach the mouse. Safe to run again.
set -eu

repo=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
bin="$HOME/.local/bin"
rule=/etc/udev/rules.d/70-aerox.rules

built=$(sh "$repo/../build-rust.sh" aerox)
mkdir -p "$bin"
rm -f "$bin/aerox"  # an older install linked aerox.py here
install -m 0755 "$built" "$bin/aerox"
echo "Installed $bin/aerox"

if cmp -s "$repo/udev/70-aerox.rules" "$rule"; then
    echo "The udev rule is already installed."
else
    echo "Installing a udev rule so this works without sudo (asks for your password):"
    sudo install -D -m 0644 "$repo/udev/70-aerox.rules" "$rule"
    sudo udevadm control --reload-rules || true
    sudo udevadm trigger --subsystem-match=hidraw || true
    echo "Installed. If aerox still can't open the mouse, replug the dongle."
fi
