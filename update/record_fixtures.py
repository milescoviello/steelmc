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


def case(name, layout, options, answers, programs, typed):
    base = tempfile.mkdtemp(prefix="steelmc-update-")
    root = os.path.join(base, "usr", "lib", "steelmc") if layout == "make" else os.path.join(base, "steelmc")
    os.makedirs(os.path.join(root, "devices"))
    with open(os.path.join(root, "devices", "steelmc_devices.py"), "w") as f:
        f.write(f'__version__ = "{VERSION}"\n')
    if layout == "git":
        os.makedirs(os.path.join(root, ".git"))
    probe = os.path.join(root, "devices", "steelmc_devices.py")
    ran, fetched, said, tmp = [], [], [], []

    def shown(text):
        for path, mark in ((probe, "$PROBE"), *[(t, "$TMP") for t in tmp], (root, "$ROOT"), (base, "$BASE")):
            text = text.replace(path, mark)
        return text

    def run(argv, *rest, check=False, **kwargs):
        argv = [str(a) for a in argv]
        ran.append([shown(a) for a in argv])
        # a key matches by its first word and then its other words anywhere after ("git rev-list" for git -C ROOT rev-list)
        key = next((k for k in programs if k not in ("which", "euid") and argv[0] == k.split()[0]
                    and all(w in argv[1:] for w in k.split()[1:])), None)
        status, out = programs.get(key, (0, "")) if key else (0, "")
        if argv[0] == "tar" and status == 0:
            os.makedirs(os.path.join(argv[argv.index("-C") + 1], "milescoviello-steelmc-abc1234"))
        if check and status:
            raise subprocess.CalledProcessError(status, argv)
        return subprocess.CompletedProcess(argv, status, stdout=out, stderr="")

    def fetch(url, accept="application/vnd.github+json"):
        fetched.append([url, accept])
        body = answers.get(url)
        if body is None:
            raise su.UpdateError("No release has been published yet." if url == su.API else f"GitHub said 404 for {url}")
        return body

    real_tmp = tempfile.TemporaryDirectory

    class Temporary(real_tmp):
        def __enter__(self):
            path = super().__enter__()
            tmp.append(path)
            return path

    asked = []

    def ask(prompt):
        asked.append(prompt)
        return typed

    which = programs.get("which", [])
    patches = [mock.patch.object(su.shutil, "which", lambda c: f"/usr/bin/{c}" if c in which else None),
               mock.patch.object(su.os, "geteuid", lambda: programs.get("euid", 1000)),
               mock.patch.object(su.sys.stdin, "isatty", lambda: typed is not None),
               mock.patch("builtins.input", ask), mock.patch.object(su.tempfile, "TemporaryDirectory", Temporary)]
    for patch in patches:
        patch.start()
    try:
        try:
            status = su.update(root=root, fetch=fetch, run=run, say=lambda line: said.append(shown(line)), **options)
        except su.UpdateError as e:
            status = 1
            said.append(f"steelmc-update: {shown(str(e))}")  # main() says it on stderr
    finally:
        for patch in reversed(patches):
            patch.stop()
        shutil.rmtree(base)
    return {"call": "update", "args": {"name": name, "layout": layout, "options": options, "installed": VERSION,
                                       "pages": {u: None if b is None else b.hex() for u, b in answers.items()},
                                       "programs": programs, "typed": typed},
            "result": {"status": status, "said": said, "asked": asked, "ran": ran, "fetched": fetched}}


def main():
    found = [{"call": "parse_version", "args": {"text": t}, "result": list(su.parse_version(t))} for t in PARSED]
    found += [{"call": "checksums", "args": {"text": t}, "result": su.checksums(t)} for t in (
        sums(DEB, RPM), f"{'A' * 64} *{DEB}\nnot a line\n{'b' * 64}  two words here\n\n", "")]
    found += [case(name, *spec) for name, spec in CASES.items()]
    with open(os.path.join(HERE, "tests", "update.json"), "w") as f:
        json.dump(found, f, indent=1)
        f.write("\n")
    print(f"{len(found)} cases")


if __name__ == "__main__":
    main()
