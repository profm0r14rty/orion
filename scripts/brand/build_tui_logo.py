#!/usr/bin/env python3
"""Render the Orion lockup as terminal half-block cell art.

Pillow is the only third-party dependency. The script reads the two shipped
lockups, resizes them with LANCZOS to the three terminal widths and emits one
text asset per variant and size:

    crates/orion-scan/assets/logo/orion-logo-{dark,light}-{l,m,s}.cells

Each cell covers two vertical pixels. A fully transparent pair is a plain
space, one opaque pixel becomes an upper- or lower-half block, and two opaque
pixels use an upper-half block with the top pixel as the foreground and the
bottom pixel as the background. Pixels below alpha 40 are transparent; partial
alpha is composited onto the variant's own background so anti-aliased edges
stay smooth.

Usage:
    python3 scripts/brand/build_tui_logo.py
    python3 scripts/brand/build_tui_logo.py --check

--check renders into a temporary directory and compares the exact text with
the committed assets. It never rewrites the working tree and exits 1 on any
missing or differing file.
"""

from __future__ import annotations

import argparse
import sys
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
LOGO_DIR = ROOT / "docs" / "media" / "logo"
OUTPUT_DIR = ROOT / "crates" / "orion-scan" / "assets" / "logo"

# (size suffix, terminal width in cells)
SIZES = (("l", 64), ("m", 44), ("s", 28))

# (suffix, source file, background surface the lockup is designed for)
VARIANTS = (
    ("dark", "orion-logo-dark.png", "#252422"),
    ("light", "orion-logo-light.png", "#FFFCF2"),
)

ALPHA_FLOOR = 40
UPPER_HALF = "\u2580"
LOWER_HALF = "\u2584"


def load_pillow() -> tuple[Any, Any]:
    """Import Pillow lazily so a missing dependency is a clean error."""
    try:
        from PIL import Image, ImageChops
    except ImportError:  # pragma: no cover - depends on the host
        print(
            "error: Pillow is required (python3 -m pip install Pillow)",
            file=sys.stderr,
        )
        raise SystemExit(2)
    return Image, ImageChops


def hex_to_rgb(value: str) -> tuple[int, int, int]:
    return (
        int(value[1:3], 16),
        int(value[3:5], 16),
        int(value[5:7], 16),
    )


def rgb_to_hex(value: tuple[int, int, int]) -> str:
    return "#{:02X}{:02X}{:02X}".format(*value)


def target_height(width: int, image: Any) -> int:
    """Aspect-correct height in pixels, rounded up to an even number."""
    height = (image.height * width + image.width - 1) // image.width
    return height + (height % 2)


def resize_premultiplied(
    image: Any, width: int, Image: Any, ImageChops: Any
) -> tuple[Any, Any, Any, Any, int]:
    """Resize the four channels separately with premultiplied colour.

    The master PNGs store transparent pixels as black, so resizing straight
    RGBA would drag a dark fringe into every edge. Premultiplying first keeps
    the composited result correct for any background.
    """
    red, green, blue, alpha = image.split()
    red = ImageChops.multiply(red, alpha)
    green = ImageChops.multiply(green, alpha)
    blue = ImageChops.multiply(blue, alpha)

    height = target_height(width, image)
    size = (width, height)
    resampling = Image.Resampling.LANCZOS
    return (
        red.resize(size, resampling),
        green.resize(size, resampling),
        blue.resize(size, resampling),
        alpha.resize(size, resampling),
        height,
    )


def composite(premultiplied: int, alpha: int, background: int) -> int:
    """Composite one premultiplied channel onto an opaque background."""
    colour = min(premultiplied, alpha)
    opaque = (background * (255 - alpha) + 127) // 255
    return min(255, colour + opaque)


def pixel_rows(
    channels: tuple[Any, Any, Any, Any],
    background: tuple[int, int, int],
    width: int,
    height: int,
) -> list[list[tuple[int, int, int] | None]]:
    """Return present pixels as composited RGB and transparent pixels as None."""
    red, green, blue, alpha = (list(channel.tobytes()) for channel in channels)
    bg_r, bg_g, bg_b = background
    rows: list[list[tuple[int, int, int] | None]] = []
    for y in range(height):
        row: list[tuple[int, int, int] | None] = []
        for x in range(width):
            index = y * width + x
            a = alpha[index]
            if a < ALPHA_FLOOR:
                row.append(None)
            else:
                row.append(
                    (
                        composite(red[index], a, bg_r),
                        composite(green[index], a, bg_g),
                        composite(blue[index], a, bg_b),
                    )
                )
        rows.append(row)
    return rows


def cell(top: tuple[int, int, int] | None, bottom: tuple[int, int, int] | None) -> str:
    """Encode one terminal cell as `char,fg,bg`."""
    if top is None and bottom is None:
        return " ,-,-"
    if top is not None and bottom is not None:
        return f"{UPPER_HALF},{rgb_to_hex(top)},{rgb_to_hex(bottom)}"
    if top is not None:
        return f"{UPPER_HALF},{rgb_to_hex(top)},-"
    if bottom is not None:
        return f"{LOWER_HALF},{rgb_to_hex(bottom)},-"
    return " ,-,-"


def render_asset(
    image: Any, width: int, background: str, Image: Any, ImageChops: Any
) -> str:
    channels = resize_premultiplied(image, width, Image, ImageChops)
    height = channels[4]
    rows = pixel_rows(channels[:4], hex_to_rgb(background), width, height)

    lines = [f"{width} {height // 2}"]
    for y in range(0, height, 2):
        lines.append("|".join(cell(rows[y][x], rows[y + 1][x]) for x in range(width)))
    return "\n".join(lines) + "\n"


def asset_name(variant: str, size: str) -> str:
    return f"orion-logo-{variant}-{size}.cells"


def generate(
    output_dir: Path, sources: dict[str, Any], Image: Any, ImageChops: Any
) -> list[tuple[str, int, int]]:
    output_dir.mkdir(parents=True, exist_ok=True)
    written: list[tuple[str, int, int]] = []
    for variant, _source, background in VARIANTS:
        for size, width in SIZES:
            text = render_asset(sources[variant], width, background, Image, ImageChops)
            name = asset_name(variant, size)
            (output_dir / name).write_text(text, encoding="utf-8")
            cells_width, cells_height = text.splitlines()[0].split()
            written.append((name, int(cells_width), int(cells_height)))
    return written


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="re-render and compare the exact text with the committed assets",
    )
    args = parser.parse_args(argv)

    Image, ImageChops = load_pillow()

    sources: dict[str, Any] = {}
    try:
        for variant, source, _background in VARIANTS:
            with Image.open(LOGO_DIR / source) as image:
                sources[variant] = image.convert("RGBA")
    except OSError as error:
        print(f"error: cannot read the source logos: {error}", file=sys.stderr)
        return 2

    if args.check:
        with tempfile.TemporaryDirectory(prefix="orion-tui-logo-") as temporary:
            rendered = Path(temporary)
            written = generate(rendered, sources, Image, ImageChops)
            failures = 0
            for name, width, height in written:
                committed = OUTPUT_DIR / name
                if not committed.exists():
                    failures += 1
                    print(f"FAIL {name}: committed file is missing", file=sys.stderr)
                    continue
                expected = committed.read_text(encoding="utf-8")
                actual = (rendered / name).read_text(encoding="utf-8")
                if expected == actual:
                    print(f"ok   {name} ({width}x{height} cells)")
                else:
                    failures += 1
                    print(
                        f"FAIL {name}: differs from the generated cells",
                        file=sys.stderr,
                    )
            if failures:
                print(
                    f"{failures} TUI logo asset(s) differ; "
                    "run scripts/brand/build_tui_logo.py to regenerate",
                    file=sys.stderr,
                )
                return 1
            print(f"all {len(written)} TUI logo assets match")
            return 0

    written = generate(OUTPUT_DIR, sources, Image, ImageChops)
    for name, width, height in written:
        print(f"wrote {OUTPUT_DIR / name} ({width}x{height} cells)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
