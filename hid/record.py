"""Record what a Python tool sends to and receives from a device, as fixtures for the Rust tools' tests.

A tool's record script builds its own simulated device, then calls run() for each command line it wants covered and
save() at the end. The trace keeps, in order, every report written ("w"), read ("r"), and every feature report set
("sf") or read ("gf", the request buffer and the reply). hid/src/fixtures.rs reads the same format.
"""
import builtins
import contextlib
import fcntl
import io
import json
import os
from unittest import mock

_HIDIOC_TYPE = ord("H")
_SET_FEATURE, _GET_FEATURE = 0x06, 0x07


class Tracer:
    """Wraps os.write, os.read and fcntl.ioctl, as they are when it starts, and logs what passes through one fd."""

    def __init__(self, fd):
        self.fd = fd
        self.trace = []

    @contextlib.contextmanager
    def active(self):
        write, read, ioctl = os.write, os.read, fcntl.ioctl

        def traced_write(fd, data):
            if fd == self.fd:
                self.trace.append(["w", bytes(data).hex()])
            return write(fd, data)

        def traced_read(fd, n):
            data = read(fd, n)
            if fd == self.fd:
                self.trace.append(["r", bytes(data).hex()])
            return data

        def traced_ioctl(fd, request, arg=0, *rest):
            if fd != self.fd or (request >> 8) & 0xFF != _HIDIOC_TYPE:
                return ioctl(fd, request, arg, *rest)
            before = bytes(arg)
            result = ioctl(fd, request, arg, *rest)
            if request & 0xFF == _SET_FEATURE:
                self.trace.append(["sf", before.hex()])
            elif request & 0xFF == _GET_FEATURE:
                self.trace.append(["gf", before.hex(), bytes(arg)[:result].hex()])
            return result

        with mock.patch("os.write", traced_write), mock.patch("os.read", traced_read), \
                mock.patch("fcntl.ioctl", traced_ioctl):
            yield self


def run(name, argv, call, tracer, input=None):
    """Run call() (a tool's command line, returning its exit status) and record it as one case.

    input is what gets typed at a prompt; a prompt with no input reads end of file, as from an empty stdin."""
    out, err = io.StringIO(), io.StringIO()

    def typed(prompt=""):
        out.write(prompt)
        if input is None:
            raise EOFError
        return input

    tracer.trace = []
    with tracer.active(), contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), \
            mock.patch.object(builtins, "input", typed):
        try:
            status = call()
        except SystemExit as e:
            status = e.code if isinstance(e.code, int) else (0 if e.code is None else 1)
    # A usage error (status 2) is argparse's own text, worded differently by each Python version; only its status counts.
    stderr = "" if status == 2 else err.getvalue()
    return {"name": name, "argv": list(argv), "input": input, "trace": tracer.trace,
            "stdout": out.getvalue(), "stderr": stderr, "status": status}


def save(path, cases):
    names = [c["name"] for c in cases]
    duplicates = sorted({n for n in names if names.count(n) > 1})
    if duplicates:
        raise SystemExit(f"duplicate case names: {duplicates}")
    with open(path, "w") as f:
        json.dump(cases, f, indent=1, ensure_ascii=False)
        f.write("\n")
