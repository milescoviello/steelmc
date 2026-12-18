#!/bin/sh
# Install the app and every tool here, for you: commands in ~/.local/bin, the app in your menu. Works on any distro.
# It builds them with Rust's cargo and installs what's missing to build and run them (cargo, and libjpeg-turbo,
# FreeType and raqm, which the keyboard's screen draws with) with your distro's own packages, adds the udev rules so
# the devices open without sudo, and loads uinput at boot. Each step is safe to run again. --yes answers yes to every
# question. --systemd starts the keyboard screen's daemon with a systemd user unit instead of an autostart entry.
set -eu

repo=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
bin="$HOME/.local/bin"
apps="$HOME/.local/share/applications"
yes=0
systemd=""
for arg in "$@"; do
    case "$arg" in
        --yes) yes=1 ;;
        --systemd) systemd=--systemd ;;
        *) echo "Usage: ./install.sh [--yes] [--systemd]"; exit 2 ;;
    esac
done

ask() {  # ask "question": true for yes
    [ "$yes" = 1 ] && return 0
    printf '%s [Y/n] ' "$1"
    read -r answer </dev/tty || return 1
    case "$answer" in [nN]*) return 1 ;; *) return 0 ;; esac
}

# ---- what's missing, and the distro's way to get it ----------------------------------------------------------------
has_lib() {  # has_lib FILE: a shared library loaded when a program runs
    for dir in /usr/lib64 /usr/lib /usr/lib/*-linux-gnu /lib64 /lib; do
        [ -e "$dir/$1" ] && return 0
    done
    return 1
}
missing=""
command -v cargo >/dev/null 2>&1 || missing="$missing cargo"
for lib in libturbojpeg.so.0 libfreetype.so.6 libraqm.so.0; do
    has_lib "$lib" || { missing="$missing libjpeg-turbo,FreeType,raqm"; break; }
done
if [ -n "$missing" ]; then
    id="" id_like=""
    [ -r /etc/os-release ] && . /etc/os-release && id="${ID:-}" && id_like="${ID_LIKE:-}"
    # cargo and the screen's libraries. On AlmaLinux and RHEL, turbojpeg is in CRB and libraqm in EPEL.
    case " $id $id_like " in
        *" arch "*|*" manjaro "*|*" endeavouros "*) base="pacman -S --needed rust libjpeg-turbo freetype2 libraqm" ;;
        *" debian "*|*" ubuntu "*)
            turbojpeg=libturbojpeg0  # Ubuntu 22.04 and 24.04 call it libturbojpeg
            apt-cache show libturbojpeg0 >/dev/null 2>&1 || turbojpeg=libturbojpeg
            base="apt-get install -y cargo $turbojpeg libfreetype6 libraqm0" ;;
        *" fedora "*|*" rhel "*) base="dnf install -y cargo turbojpeg freetype libraqm" ;;
        *" opensuse"*|*" suse "*) base="zypper install -y cargo libturbojpeg0 libfreetype6 libraqm0" ;;
        *" gentoo "*) base="emerge --noreplace virtual/rust media-libs/libjpeg-turbo media-libs/freetype media-libs/raqm" ;;
        *" void "*) base="xbps-install -y cargo libjpeg-turbo freetype libraqm" ;;
        *" alpine "*) base="apk add cargo libturbojpeg freetype libraqm" ;;
        *) base="" ;;
    esac
    echo "Missing:$missing"
    if [ -n "$base" ] && ask "Install it with your package manager (sudo $base)?"; then
        # shellcheck disable=SC2086
        sudo $base || echo "That didn't finish."
    elif [ -z "$base" ]; then
        echo "Install Rust's cargo, libjpeg-turbo, FreeType and raqm with your package manager, then run this again."
    fi
    command -v cargo >/dev/null 2>&1 || { echo "cargo builds everything here. https://rustup.rs has it for any distro."; exit 1; }
fi

# ---- the tools, their udev rules, and the app ------------------------------------------------------------------------
sh "$repo/aerox/install.sh"
sh "$repo/arctis/install.sh" || echo "arctis wasn't installed."
sh "$repo/devices/install.sh"
sh "$repo/apex-analog/install.sh"
bash "$repo/apex-oled/install.sh" $systemd

# apex-analog's virtual controllers need uinput; this loads it at every boot, not just now.
if [ ! -e /etc/modules-load.d/steelmc.conf ] && [ ! -e /usr/lib/modules-load.d/steelmc.conf ]; then
    { sudo mkdir -p /etc/modules-load.d && echo uinput | sudo tee /etc/modules-load.d/steelmc.conf >/dev/null && echo "uinput will load at boot"; } || true
fi

mkdir -p "$bin" "$apps"
# in a clone, steelmc-update pulls, then runs this script again
for program in steelmc steelmc-update steelmc-tray steelmc-audio; do
    built=$(sh "$repo/build-rust.sh" "$program")
    rm -f "$bin/$program"  # an older install linked a Python file here
    install -m 0755 "$built" "$bin/$program"
    echo "Installed $bin/$program"
done
sed "s|^Exec=.*|Exec=$bin/steelmc|" "$repo/gui/net.local.steelmc.desktop" > "$apps/net.local.steelmc.desktop"
echo "Added SteelMC to the app menu"
# the window loads these when it opens: xkbcommon always, EGL and Wayland's on Wayland, GLX and X11's on X11. Any
# desktop has them; a minimal install may not.
absent=""
for lib in libxkbcommon.so.0 libEGL.so.1 libwayland-client.so.0 libwayland-egl.so.1 libwayland-cursor.so.0 \
           libGL.so.1 libX11.so.6 libX11-xcb.so.1 libxcb.so.1 libXcursor.so.1 libXi.so.6 libxkbcommon-x11.so.0; do
    has_lib "$lib" || absent="$absent $lib"
done
[ -z "$absent" ] || echo "SteelMC's window loads these, which aren't installed:$absent. Install them if it doesn't open."
command -v fc-match >/dev/null 2>&1 || echo "The app finds the desktop's font with fontconfig's fc-match: install fontconfig."
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Add $bin to your PATH to run these by name (most distros do it at your next login)." ;;
esac
echo
echo "Done. Open SteelMC from your menu, or run: steelmc"
