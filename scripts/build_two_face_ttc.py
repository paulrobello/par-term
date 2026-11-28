#!/usr/bin/env python3
"""Build par-term-fonts/fonts/TwoFace.ttc, a two-face TrueType collection.

The collection is a test fixture for the shaper's face-index tests
(par-term-fonts/tests/text_shaper_golden.rs). Those tests need one font file
whose face 0 and face 1 shape the same text differently. It is built from
two freely licensed fonts, so nothing proprietary is involved:

  face 0  par-term-fonts/fonts/DejaVuSansMono.ttf
          DejaVu license, fonts/LICENSE-DejaVu.txt
  face 1  Hack Regular
          MIT, Source Foundry Authors, with DejaVu-derived parts in the
          public domain, fonts/LICENSE-Hack.txt. Taken from the
          `epaint_default_fonts` crate in the cargo registry.

A collection is not the two fonts with a header prepended: each face's
table directory holds absolute offsets into the file, and its checksums
depend on them, so they have to be relocated. That is what fontTools does
here; an earlier hand-rolled version that only copied the bytes produced a
file whose faces read as garbage.

The output is committed, so this only needs to run when a face changes:

    uv run --with fonttools python scripts/build_two_face_ttc.py

`uv run --with` keeps fontTools in a throwaway environment. With plain
python, install fonttools first. Requires Python 3.9+.
"""
from __future__ import annotations

import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FONTS = ROOT / "par-term-fonts" / "fonts"
FACE_0 = FONTS / "DejaVuSansMono.ttf"
OUT = FONTS / "TwoFace.ttc"
HACK = "Hack-Regular.ttf"


def locate_hack() -> Path:
    """Find Hack Regular in the extracted `epaint_default_fonts` crate."""
    if len(sys.argv) > 1:
        path = Path(sys.argv[1])
        if path.is_file():
            return path
        raise SystemExit(f"no such file: {path}")
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    registry = cargo_home / "registry" / "src"
    found = sorted(registry.glob(f"*/epaint_default_fonts-*/fonts/{HACK}"))
    if not found:
        raise SystemExit(
            f"{HACK} not found under {registry}. Run `cargo fetch`, or pass "
            "the path to the font as the first argument."
        )
    return found[-1]


def main() -> int:
    try:
        from fontTools.ttLib import TTCollection, TTFont
    except ImportError:
        raise SystemExit(
            "fontTools is required. Run this with `uv run --with fonttools python …` "
            "or install the `fonttools` package."
        )

    hack = locate_hack()
    collection = TTCollection()
    collection.fonts = [
        # Keep each face's tables as they are: no recomputed bounding boxes or
        # modification timestamps, so the faces equal their standalone files.
        TTFont(str(path), recalcBBoxes=False, recalcTimestamp=False)
        for path in (FACE_0, hack)
    ]
    collection.save(str(OUT))
    print(f"wrote {OUT.relative_to(ROOT)}: {OUT.stat().st_size} bytes")
    print(f"  face 0: {FACE_0.name}")
    print(f"  face 1: {HACK} from {hack}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
