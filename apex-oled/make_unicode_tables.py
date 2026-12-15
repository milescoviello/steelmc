#!/usr/bin/env python3
"""Write src/unicode.rs: which characters Python's unicodedata calls combining marks, and which it gives a strong
right-to-left or left-to-right direction, as the text layout reads them. Run it with the Python the fixtures are
recorded with; CI checks the file is current."""
import os
import sys
import unicodedata

HERE = os.path.dirname(os.path.realpath(__file__))


def ranges(test):
    out, start = [], None
    for cp in range(sys.maxunicode + 2):
        inside = cp <= sys.maxunicode and test(chr(cp))
        if inside and start is None:
            start = cp
        elif not inside and start is not None:
            out.append((start, cp - 1))
            start = None
    return out


def table(name, doc, found):
    rows = "\n".join(f"    (0x{a:X}, 0x{b:X})," for a, b in found)
    return f"/// {doc}\n#[rustfmt::skip]\n#[allow(clippy::unreadable_literal)]\npub const {name}: [(u32, u32); {len(found)}] = [\n{rows}\n];\n"


TABLES = [
    ("MARKS", "General category Mn, Mc or Me.", lambda c: unicodedata.category(c) in ("Mn", "Mc", "Me")),
    ("RIGHT_TO_LEFT", "Bidirectional class R or AL.", lambda c: unicodedata.bidirectional(c) in ("R", "AL")),
    ("LEFT_TO_RIGHT", "Bidirectional class L, EN or AN (numbers read left to right).",
     lambda c: unicodedata.bidirectional(c) in ("L", "EN", "AN")),
    ("WIDE", "East Asian width W or F: full-width text, written without spaces.",
     lambda c: unicodedata.east_asian_width(c) in ("W", "F")),
    ("SPACE", "What Python's str.isspace() and str.split() take for whitespace.", lambda c: c.isspace()),
]

if __name__ == "__main__":
    text = (f"//! Character properties from Unicode {unicodedata.unidata_version}, as Python's unicodedata has them.\n"
            "//! Made by make_unicode_tables.py; don't edit by hand.\n\n")
    text += "\n".join(table(name, doc, ranges(test)) for name, doc, test in TABLES)
    with open(os.path.join(HERE, "src", "unicode.rs"), "w") as f:
        f.write(text)
