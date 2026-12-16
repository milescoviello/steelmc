#!/usr/bin/env python3
"""Record what steelmc_update.update() does in each situation below into tests/update.json, for the Rust steelmc-update
to match: what it says, the programs it runs, what it fetches, and how it ends. GitHub, the programs, the terminal and
the install folder are stand-ins. Run it after changing steelmc_update.py; CI checks the file is current."""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from unittest import mock

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)
import steelmc_update as su  # noqa: E402

VERSION = "0.1.0"
DEB, RPM, PKG = "steelmc_1.2.0_amd64.deb", "steelmc-1.2.0-1.x86_64.rpm", "steelmc-1.2.0-1-x86_64.pkg.tar.zst"
BODIES = {DEB: b"deb package", RPM: b"rpm package", PKG: b"arch package", "tarball": b"source tarball"}


def sums(*names, wrong=()):
    return "".join(f"{'0' * 64 if n in wrong else hashlib.sha256(BODIES[n]).hexdigest()}  {n}\n" for n in names)


def release(version="1.2.0", assets=(DEB, RPM, PKG, "SHA256SUMS"), notes="Notes."):
    return {"tag_name": f"v{version}", "body": notes, "html_url": f"https://github.com/{su.REPO}/releases/tag/v{version}",
            "tarball_url": "https://api.github.com/tarball", "assets": [
                {"name": n, "browser_download_url": f"https://github.com/dl/{n}"} for n in assets]}


def pages(rel=None, sums_text=None, broken=()):
    """What each URL answers: the release, SHA256SUMS and the packages; `broken` URLs fail."""
    rel = release() if rel is None else rel
    out = {su.API: json.dumps(rel).encode(), "https://api.github.com/tarball": BODIES["tarball"],
           "https://github.com/dl/SHA256SUMS": (sums(DEB, RPM, PKG) if sums_text is None else sums_text).encode()}
    out.update({f"https://github.com/dl/{n}": BODIES[n] for n in (DEB, RPM, PKG)})
    for url in broken:
        out[url] = None
    return out


# name: (layout, options, pages, programs, typed). layout: git, make or plain (a folder that is neither). programs:
# command -> (status, stdout), "which" -> the commands on PATH, and "euid". typed: what the terminal answers when asked,
# or None for no terminal.
CASES = {
    "git-check-up-to-date": ("git", {"check_only": True}, {}, {"git rev-list": (0, "0\n")}, None),
    "git-check-behind": ("git", {"check_only": True}, {}, {"git rev-list": (0, "3\n")}, None),
    "git-update": ("git", {}, {}, {}, None),
    "git-update-yes": ("git", {"yes": True}, {}, {}, None),
    "git-pull-fails": ("git", {}, {}, {"git pull": (1, "")}, None),
    "aur-git": ("plain", {}, {}, {"which": ["pacman"], "pacman": (0, "/x is owned by steelmc-git r101-1\n")}, None),
    "copy": ("plain", {}, {}, {}, None),
    "copy-check-newer": ("plain", {"check_only": True}, pages(), {}, None),
    "deb-check-newer": ("plain", {"check_only": True}, pages(), {"which": ["dpkg"], "dpkg": (0, "steelmc: /x\n")}, None),
    "deb-up-to-date": ("plain", {"yes": True}, pages(release(VERSION)), {"which": ["dpkg"], "dpkg": (0, "")}, None),
    "deb-older-release": ("plain", {"yes": True}, pages(release("0.0.9")), {"which": ["dpkg"], "dpkg": (0, "")}, None),
    "deb-update": ("plain", {"yes": True}, pages(), {"which": ["dpkg", "apt-get"], "dpkg": (0, "")}, None),
    "deb-update-dpkg-only": ("plain", {"yes": True}, pages(), {"which": ["dpkg"], "dpkg": (0, "")}, None),
    "deb-update-as-root": ("plain", {"yes": True}, pages(), {"which": ["dpkg", "apt-get"], "dpkg": (0, ""), "euid": 0},
                           None),
    "deb-update-graphical": ("plain", {"yes": True, "graphical": True}, pages(),
                             {"which": ["dpkg", "apt-get", "pkexec"], "dpkg": (0, "")}, None),
    "deb-graphical-no-pkexec": ("plain", {"yes": True, "graphical": True}, pages(),
                                {"which": ["dpkg", "apt-get"], "dpkg": (0, "")}, None),
    "deb-asks-yes": ("plain", {}, pages(), {"which": ["dpkg", "apt-get"], "dpkg": (0, "")}, ""),
    "deb-asks-no": ("plain", {}, pages(), {"which": ["dpkg", "apt-get"], "dpkg": (0, "")}, " No thanks"),
    "deb-not-a-terminal": ("plain", {}, pages(), {"which": ["dpkg", "apt-get"], "dpkg": (0, "")}, None),
    "deb-not-owned": ("plain", {"yes": True}, pages(), {"which": ["dpkg"], "dpkg": (1, "")}, None),
    "deb-checksum-wrong": ("plain", {"yes": True}, pages(sums_text=sums(DEB, RPM, PKG, wrong=[DEB])),
                           {"which": ["dpkg", "apt-get"], "dpkg": (0, "")}, None),
    "deb-not-in-sums": ("plain", {"yes": True}, pages(sums_text=sums(RPM)), {"which": ["dpkg", "apt-get"],
                                                                             "dpkg": (0, "")}, None),
    "deb-no-sums": ("plain", {"yes": True}, pages(release(assets=(DEB, RPM))), {"which": ["dpkg"], "dpkg": (0, "")},
                    None),
    "deb-no-package": ("plain", {"yes": True}, pages(release(assets=(RPM, "SHA256SUMS"))),
                       {"which": ["dpkg"], "dpkg": (0, "")}, None),
    "deb-install-fails": ("plain", {"yes": True}, pages(), {"which": ["dpkg", "apt-get"], "dpkg": (0, ""),
                                                            "apt-get": (100, ""), "sudo": (100, "")}, None),
    "rpm-dnf": ("plain", {"yes": True}, pages(), {"which": ["rpm", "dnf"], "rpm": (0, "steelmc-1.0\n")}, None),
    "rpm-zypper": ("plain", {"yes": True}, pages(), {"which": ["rpm", "zypper"], "rpm": (0, "steelmc-1.0\n")}, None),
    "rpm-only": ("plain", {"yes": True}, pages(), {"which": ["rpm"], "rpm": (0, "steelmc-1.0\n")}, None),
    "rpm-not-owned-message": ("plain", {"yes": True}, pages(), {"which": ["rpm"], "rpm": (0, "file /x is not owned")},
                              None),
    "arch": ("plain", {"yes": True}, pages(), {"which": ["pacman"], "pacman": (0, "/x is owned by steelmc 1.0-1\n")},
             None),
    "release-not-published": ("plain", {"yes": True}, {su.API: None}, {"which": ["dpkg"], "dpkg": (0, "")}, None),
    "download-fails": ("plain", {"yes": True}, pages(broken=[f"https://github.com/dl/{DEB}"]),
                       {"which": ["dpkg", "apt-get"], "dpkg": (0, "")}, None),
    "make-update": ("make", {"yes": True}, pages(), {}, None),
    "make-build-fails": ("make", {"yes": True}, pages(), {"make": (2, "")}, None),
    "make-install-fails": ("make", {"yes": True}, pages(), {"sudo": (2, "")}, None),
    "make-check-newer": ("make", {"check_only": True}, pages(), {}, None),
    "version-with-more-parts": ("plain", {"check_only": True}, pages(release("0.1.0.1")),
                                {"which": ["dpkg"], "dpkg": (0, "")}, None),
    "version-tens": ("plain", {"check_only": True}, pages(release("0.10.0")), {"which": ["dpkg"], "dpkg": (0, "")},
                     None),
    "version-suffix": ("plain", {"check_only": True}, pages(release("0.1.0-rc1")),
                       {"which": ["dpkg"], "dpkg": (0, "")}, None),
}
PARSED = ["v1.2.3", "1.2.3", " v0.10 ", "1", "v", "", "abc", "1.2.3-rc1", "1..2", "v01.002"]


class Stage:
    """A stand-in world for one call: an install folder laid out as `layout`, GitHub answering `answers`, and
    `programs` answering as recorded. Paths in what's kept read as $PROBE, $TMP, $ROOT and $BASE."""

    def __init__(self, layout, answers, programs, typed=None):
        self.base = tempfile.mkdtemp(prefix="steelmc-update-")
        self.root = os.path.join(self.base, "usr", "lib", "steelmc") if layout == "make" else os.path.join(self.base, "steelmc")
        os.makedirs(os.path.join(self.root, "devices"))
        with open(os.path.join(self.root, "devices", "steelmc_devices.py"), "w") as f:
            f.write(f'__version__ = "{VERSION}"\n')
        if layout == "git":
            os.makedirs(os.path.join(self.root, ".git"))
        self.probe = os.path.join(self.root, "devices", "steelmc_devices.py")
        self.answers, self.programs, self.typed = answers, programs, typed
        self.ran, self.fetched, self.tmp, self.asked = [], [], [], []

    def shown(self, text):
        for path, mark in ((self.probe, "$PROBE"), *[(t, "$TMP") for t in self.tmp], (self.root, "$ROOT"), (self.base, "$BASE")):
            text = text.replace(path, mark)
        return text

    def run(self, argv, *rest, check=False, **kwargs):
        argv = [str(a) for a in argv]
        self.ran.append([self.shown(a) for a in argv])
        # a key matches by its first word and then its other words anywhere after ("git rev-list" for git -C ROOT rev-list)
        key = next((k for k in self.programs if k not in ("which", "euid") and argv[0] == k.split()[0]
                    and all(w in argv[1:] for w in k.split()[1:])), None)
        status, out = self.programs.get(key, (0, "")) if key else (0, "")
        if argv[0] == "tar" and status == 0:
            os.makedirs(os.path.join(argv[argv.index("-C") + 1], "milescoviello-steelmc-abc1234"))
        if check and status:
            raise subprocess.CalledProcessError(status, argv)
        return subprocess.CompletedProcess(argv, status, stdout=out, stderr="")

    def fetch(self, url, accept="application/vnd.github+json"):
        self.fetched.append([url, accept])
        body = self.answers.get(url)
        if body is None:
            raise su.UpdateError("No release has been published yet." if url == su.API else f"GitHub said 404 for {url}")
        return body

    def __enter__(self):
        stage = self
        real_tmp = tempfile.TemporaryDirectory

        class Temporary(real_tmp):
            def __enter__(self):
                path = super().__enter__()
                stage.tmp.append(path)
                return path

        def ask(prompt):
            self.asked.append(prompt)
            return self.typed

        which = self.programs.get("which", [])
        self.patches = [mock.patch.object(su.shutil, "which", lambda c: f"/usr/bin/{c}" if c in which else None),
                        mock.patch.object(su.os, "geteuid", lambda: self.programs.get("euid", 1000)),
                        mock.patch.object(su.sys.stdin, "isatty", lambda: self.typed is not None),
                        mock.patch("builtins.input", ask), mock.patch.object(su.tempfile, "TemporaryDirectory", Temporary)]
        for patch in self.patches:
            patch.start()
        return self

    def __exit__(self, *_):
        for patch in reversed(self.patches):
            patch.stop()
        shutil.rmtree(self.base)

    def pages(self):
        return {u: None if b is None else b.hex() for u, b in self.answers.items()}


def case(name, layout, options, answers, programs, typed):
    said = []
    with Stage(layout, answers, programs, typed) as stage:
        try:
            status = su.update(root=stage.root, fetch=stage.fetch, run=stage.run, say=lambda line: said.append(stage.shown(line)),
                               **options)
        except su.UpdateError as e:
            status = 1
            said.append(f"steelmc-update: {stage.shown(str(e))}")  # main() says it on stderr
    return {"call": "update", "args": {"name": name, "layout": layout, "options": options, "installed": VERSION,
                                       "pages": stage.pages(), "programs": programs, "typed": typed},
            "result": {"status": status, "said": said, "asked": stage.asked, "ran": stage.ran, "fetched": stage.fetched}}


NOW = 1765000000.5
DEB_OWNED = {"which": ["dpkg"], "dpkg": (0, "steelmc: /x\n")}
# name: (layout, pages, programs, state file before (None for none), turned off)
APP_CASES = {
    "app-first-look-newer": ("plain", pages(), DEB_OWNED, None, False),
    "app-first-look-up-to-date": ("plain", pages(release(VERSION)), DEB_OWNED, None, False),
    "app-looked-recently": ("plain", pages(), DEB_OWNED, json.dumps({"checked": NOW - 100, "latest": "1.1.0"}), False),
    "app-looked-a-day-ago": ("plain", pages(), DEB_OWNED, json.dumps({"checked": NOW - 86400, "latest": "1.1.0"}), False),
    "app-dismissed": ("plain", pages(), DEB_OWNED, json.dumps({"checked": NOW - 10, "latest": "1.2.0", "dismissed": "1.2.0"}),
                      False),
    "app-dismissed-an-older-one": ("plain", pages(), DEB_OWNED,
                                   json.dumps({"checked": NOW - 10, "latest": "1.2.0", "dismissed": "1.1.0"}), False),
    "app-offline": ("plain", {su.API: None}, DEB_OWNED, None, False),
    "app-offline-keeps-what-it-knew": ("plain", {su.API: None}, DEB_OWNED,
                                       json.dumps({"checked": NOW - 90000, "latest": "1.2.0"}), False),
    "app-release-not-json": ("plain", {su.API: b"<html>"}, DEB_OWNED, None, False),
    "app-git-clone": ("git", pages(), {}, None, False),
    "app-copy": ("plain", pages(), {}, None, False),
    "app-aur-git": ("plain", pages(), {"which": ["pacman"], "pacman": (0, "/x is owned by steelmc-git r101-1\n")}, None, False),
    "app-make-install": ("make", pages(), {}, None, False),
    "app-turned-off": ("plain", pages(), DEB_OWNED, None, True),
    "app-state-not-json": ("plain", pages(), DEB_OWNED, "not json", False),
    "app-state-not-an-object": ("plain", pages(), DEB_OWNED, "[1, 2]", False),
}
DISMISS_CASES = {"dismiss-fresh": None, "dismiss-keeps-the-rest": json.dumps({"checked": NOW, "latest": "1.2.0"}),
                 "dismiss-replaces-an-older-one": json.dumps({"latest": "1.3.0", "dismissed": "1.2.0"}),
                 "dismiss-over-a-list": "[1, 2]"}


def with_state(before, call):
    """Runs `call` with the state file holding `before` (None for no file); what it returned, and the file after."""
    folder = tempfile.mkdtemp(prefix="steelmc-state-")
    path = os.path.join(folder, "steelmc", "update.json")
    if before is not None:
        os.makedirs(os.path.dirname(path))
        with open(path, "w") as f:
            f.write(before)
    with mock.patch.dict(os.environ, {"XDG_STATE_HOME": folder}):
        result = call()
    after = open(path).read() if os.path.exists(path) else None
    shutil.rmtree(folder)
    return result, after


def app_case(name, layout, answers, programs, before, off):
    with Stage(layout, answers, programs) as stage:
        with mock.patch.dict(os.environ, {"STEELMC_NO_UPDATE_CHECK": "1"} if off else {}):
            offer, after = with_state(before, lambda: su.check_for_app(NOW, stage.fetch, stage.root, stage.run))
    return {"call": "check_for_app", "args": {"name": name, "layout": layout, "pages": stage.pages(), "programs": programs,
                                              "installed": VERSION, "now": NOW, "state": before, "off": off},
            "result": {"offer": offer, "state": after, "ran": stage.ran, "fetched": stage.fetched}}


def dismiss_case(name, before):
    _, after = with_state(before, lambda: su.dismiss("1.2.0"))
    return {"call": "dismiss", "args": {"name": name, "version": "1.2.0", "state": before}, "result": {"state": after}}


def main():
    found = [{"call": "parse_version", "args": {"text": t}, "result": list(su.parse_version(t))} for t in PARSED]
    found += [{"call": "checksums", "args": {"text": t}, "result": su.checksums(t)} for t in (
        sums(DEB, RPM), f"{'A' * 64} *{DEB}\nnot a line\n{'b' * 64}  two words here\n\n", "")]
    found += [case(name, *spec) for name, spec in CASES.items()]
    found += [app_case(name, *spec) for name, spec in APP_CASES.items()]
    found += [dismiss_case(name, before) for name, before in DISMISS_CASES.items()]
    with open(os.path.join(HERE, "tests", "update.json"), "w") as f:
        json.dump(found, f, indent=1)
        f.write("\n")
    print(f"{len(found)} cases")


if __name__ == "__main__":
    main()
