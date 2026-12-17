#!/bin/bash
# Install apex-oled: build apex-oled and apex-oledd, add the udev rule, seed a config, and start the daemon at login:
# with an autostart entry and apex-oledd-supervise, or with --systemd a systemd user unit (restarts on failure, logs to
# the journal). Idempotent - safe to re-run after a git pull, and choosing one takes the other away.
set -euo pipefail

REPO="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
BIN="$HOME/.local/bin"
CFG="$HOME/.config/apex-oled"
UNITS="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
SYSTEMD=0
[ "${1:-}" = "--systemd" ] && SYSTEMD=1
if [ "$SYSTEMD" = 1 ] && ! systemctl --user show-environment >/dev/null 2>&1; then
    echo "--systemd needs a systemd user session, and systemctl --user doesn't answer here. Run it without --systemd."
    exit 1
fi

echo "repo: $REPO"
mkdir -p "$BIN" "$CFG" "$HOME/.config/autostart"

built="$(sh "$REPO/../build-rust.sh" apex-oled)"
for f in apex-oled apex-oledd; do
    rm -f "$BIN/$f"  # an older install linked the Python version here
    install -m 0755 "$(dirname "$built")/$f" "$BIN/$f"
    echo "  installed $BIN/$f"
done
rm -f "$BIN/apex-oled-test"  # the Python version's test suite, linked by an older install
ln -sfn "$REPO/apex-oledd-supervise" "$BIN/apex-oledd-supervise"
echo "  linked $BIN/apex-oledd-supervise"
echo "  a daemon already running keeps its old code until it's restarted"

if [ ! -e "$CFG/config.toml" ]; then
    cp "$REPO/config.example.toml" "$CFG/config.toml"
    echo "  wrote $CFG/config.toml"
else
    echo "  kept existing $CFG/config.toml"
fi

if [ "$SYSTEMD" = 1 ]; then
    # a systemd user unit runs the daemon, restarts it if it crashes and logs to the journal
    mkdir -p "$UNITS"
    sed "s|^ExecStart=.*|ExecStart=$BIN/apex-oledd|" "$REPO/apex-oledd.service" > "$UNITS/apex-oledd.service"
    systemctl --user daemon-reload
    systemctl --user enable apex-oledd.service
    rm -f "$HOME/.config/autostart/apex-oledd.desktop"
    echo "  wrote $UNITS/apex-oledd.service and enabled it (logs: journalctl --user -u apex-oledd)"
else
    # autostart the daemon under its supervisor (KDE/GNOME/XFCE all read this)
    sed "s|Exec=apex-oledd-supervise|Exec=$BIN/apex-oledd-supervise|" \
        "$REPO/apex-oledd.desktop" > "$HOME/.config/autostart/apex-oledd.desktop"
    echo "  wrote ~/.config/autostart/apex-oledd.desktop"
    if [ -e "$UNITS/apex-oledd.service" ]; then
        systemctl --user disable apex-oledd.service >/dev/null 2>&1 || true
        rm -f "$UNITS/apex-oledd.service"
        echo "  took away the systemd unit an earlier --systemd install wrote"
    fi
fi

# hidraw is root-only by default; this grants the logged-in user access.
RULE=/etc/udev/rules.d/99-steelseries-apex-oled.rules
if [ ! -e "$RULE" ]; then
    echo
    echo "The udev rule needs root (so the panel works without sudo):"
    sudo install -D -m 0644 "$REPO/udev/99-steelseries-apex-oled.rules" "$RULE"
    sudo udevadm control --reload-rules || true
    sudo udevadm trigger --subsystem-match=hidraw --action=change || true
    echo "  installed $RULE"
else
    echo "  kept existing $RULE"
fi

echo
if "$BIN/apex-oled" info; then
    echo
    if [ "$SYSTEMD" = 1 ]; then
        echo "Start it now with:  systemctl --user start apex-oledd"
    else
        echo "Start it now with:  $BIN/apex-oledd-supervise &"
    fi
fi
