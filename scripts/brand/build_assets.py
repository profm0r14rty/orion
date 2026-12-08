#!/usr/bin/env python3
"""Derive every Orion brand asset from the two source logo PNGs.

Pillow is the only third-party dependency. The script is deterministic: no
timestamps, no randomness, fixed resampling (LANCZOS) and fixed geometry.

Usage:
    python3 scripts/brand/build_assets.py
    python3 scripts/brand/build_assets.py --check

--check renders into a temporary directory and compares decoded pixels with
the committed files. It never rewrites the working tree and exits 1 on any
missing or differing asset.
"""

from __future__ import annotations

import argparse
import sys
import tempfile
import tomllib
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
SOURCE_DIR = ROOT / "docs" / "media" / "logo" / "source"
OUTPUT_DIR = ROOT / "docs" / "media" / "logo"
BRAND_FILE = Path(__file__).with_name("brand.toml")

MARK_MIN_GAP = 40
MARK_EXPECTED_WIDTH = (600, 700)  # about 640 px of the 1715 px source
SOCIAL_SIZE = (1200, 630)
SOCIAL_LOGO_WIDTH = 0.60
FAVICON_SIZES = ((16, 16), (32, 32), (48, 48), (64, 64))
ICON_FILL_RATIO = 0.76


def load_pillow() -> Any:
    """Import Pillow lazily so a missing dependency is a clean error."""
    try:
        from PIL import Image
    except ImportError:  # pragma: no cover - depends on the host
        print(
            "error: Pillow is required (python3 -m pip install Pillow)",
            file=sys.stderr,
        )
        raise SystemExit(2)
    return Image


def load_brand() -> tuple[dict[str, str], list[dict[str, str]]]:
    with BRAND_FILE.open("rb") as handle:
        data = tomllib.load(handle)

    tokens: dict[str, str] = {}
    for entry in data.get("token", []):
        name = entry["name"]
        value = entry["hex"]
        if not (
            len(value) == 7
            and value.startswith("#")
            and all(c in "0123456789ABCDEF" for c in value[1:])
        ):
            raise ValueError(f"token {name!r} is not an uppercase #RRGGBB value")
        if name in tokens:
            raise ValueError(f"duplicate token {name!r}")
        tokens[name] = value

    required = {"flame", "off-white", "taupe", "ink", "deep-ink", "mid"}
    missing = required - tokens.keys()
    if missing:
        raise ValueError(f"brand.toml is missing tokens: {sorted(missing)}")

    pairs = data.get("contrast", [])
    for pair in pairs:
        for role in ("fg", "bg"):
            if pair[role] not in tokens:
                raise ValueError(f"contrast pair references unknown token {pair[role]!r}")
    return tokens, pairs


def hex_to_rgba(value: str) -> tuple[int, int, int, int]:
    return (
        int(value[1:3], 16),
        int(value[3:5], 16),
        int(value[5:7], 16),
        255,
    )


def relative_luminance(value: str) -> float:
    channels = [int(value[i : i + 2], 16) / 255.0 for i in (1, 3, 5)]
    linear = [
        c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
        for c in channels
    ]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def contrast_ratio(fg: str, bg: str) -> float:
    first, second = sorted(
        (relative_luminance(fg), relative_luminance(bg)), reverse=True
    )
    return (first + 0.05) / (second + 0.05)


def print_contrast_table(tokens: dict[str, str], pairs: list[dict[str, str]]) -> None:
    print("WCAG 2.x contrast (sRGB relative luminance)")
    print(f"{'foreground':<12} {'background':<12} {'ratio':>6}  "
          f"{'AA text':<8} {'AA large':<8} {'non-text':<8} context")
    for pair in pairs:
        fg = tokens[pair["fg"]]
        bg = tokens[pair["bg"]]
        ratio = contrast_ratio(fg, bg)
        print(
            f"{pair['fg']:<12} {pair['bg']:<12} {ratio:>6.2f}  "
            f"{'pass' if ratio >= 4.5 else 'fail':<8} "
            f"{'pass' if ratio >= 3.0 else 'fail':<8} "
            f"{'pass' if ratio >= 3.0 else 'fail':<8} {pair['context']}"
        )
    print(
        "note: flame is an accent graphic only and is never used for body text; "
        "it is judged by the 3:1 non-text threshold."
    )


def find_mark_split(logo: Any, threshold: int = 8) -> tuple[int, tuple[int, int]]:
    """Return the crop width and transparent gap before the wordmark's 'r'."""
    alpha = logo.getchannel("A").point(lambda p: 255 if p > threshold else 0)
    width, height = logo.size
    occupied: list[bool] = []
    for x in range(width):
        column = alpha.crop((x, 0, x + 1, height))
        occupied.append(column.getbbox() is not None)

    runs: list[tuple[int, int]] = []
    start: int | None = None
    for x, is_occupied in enumerate(occupied):
        if not is_occupied and start is None:
            start = x
        elif is_occupied and start is not None:
            runs.append((start, x - 1))
            start = None
    if start is not None:
        runs.append((start, width - 1))

    for begin, end in runs:
        if end - begin + 1 >= MARK_MIN_GAP and begin >= width * 0.20:
            split = (begin + end + 1) // 2
            if not MARK_EXPECTED_WIDTH[0] <= split <= MARK_EXPECTED_WIDTH[1]:
                raise ValueError(
                    f"mark crop width {split} px is outside the expected "
                    f"{MARK_EXPECTED_WIDTH} range"
                )
            return split, (begin, end)

    raise ValueError("could not find the transparent gap before the wordmark")


def trim(logo: Any, threshold: int = 8) -> Any:
    alpha = logo.getchannel("A").point(lambda p: 255 if p > threshold else 0)
    bbox = alpha.getbbox()
    if bbox is None:
        raise ValueError("image is fully transparent")
    return logo.crop(bbox)


def fit(logo: Any, max_width: int, max_height: int, Image: Any) -> Any:
    scale = min(max_width / logo.width, max_height / logo.height)
    size = (max(1, round(logo.width * scale)), max(1, round(logo.height * scale)))
    return logo.resize(size, Image.Resampling.LANCZOS)


def make_icon(mark: Any, size: int, tokens: dict[str, str], Image: Any) -> Any:
    canvas = Image.new("RGBA", (size, size), hex_to_rgba(tokens["deep-ink"]))
    inner = round(size * ICON_FILL_RATIO)
    scaled = fit(mark, inner, inner, Image)
    canvas.alpha_composite(
        scaled,
        ((size - scaled.width) // 2, (size - scaled.height) // 2),
    )
    return canvas


def make_social(dark_logo: Any, tokens: dict[str, str], Image: Any) -> Any:
    width, height = SOCIAL_SIZE
    canvas = Image.new("RGBA", SOCIAL_SIZE, hex_to_rgba(tokens["deep-ink"]))
    logo_width = round(width * SOCIAL_LOGO_WIDTH)
    logo_height = round(dark_logo.height * logo_width / dark_logo.width)
    scaled = dark_logo.resize((logo_width, logo_height), Image.Resampling.LANCZOS)
    canvas.alpha_composite(
        scaled,
        ((width - logo_width) // 2, (height - logo_height) // 2),
    )
    return canvas


def save_png(image: Any, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path, format="PNG", optimize=True)


def render_assets(
    output_dir: Path,
    sources: tuple[Any, Any],
    tokens: dict[str, str],
    Image: Any,
) -> dict[str, Any]:
    dark_logo, light_logo = sources
    if dark_logo.size != light_logo.size:
        raise ValueError("the dark and light logos have different dimensions")

    mark_width, gap = find_mark_split(dark_logo)
    mark = dark_logo.crop((0, 0, mark_width, dark_logo.height))
    mark_content = trim(mark)

    output_dir.mkdir(parents=True, exist_ok=True)

    save_png(dark_logo, output_dir / "orion-logo-dark.png")
    save_png(light_logo, output_dir / "orion-logo-light.png")
    save_png(mark, output_dir / "orion-mark.png")

    icon_256 = make_icon(mark_content, 256, tokens, Image)
    icon_256.save(
        output_dir / "favicon.ico",
        format="ICO",
        sizes=FAVICON_SIZES,
    )
    save_png(
        make_icon(mark_content, 180, tokens, Image),
        output_dir / "apple-touch-icon.png",
    )
    save_png(
        make_icon(mark_content, 192, tokens, Image),
        output_dir / "icon-192.png",
    )
    save_png(
        make_icon(mark_content, 512, tokens, Image),
        output_dir / "icon-512.png",
    )

    social = make_social(dark_logo, tokens, Image)
    save_png(social, output_dir / "social-preview.png")
    save_png(social, output_dir / "og-image.png")

    return {
        "source_size": dark_logo.size,
        "mark_width": mark_width,
        "mark_gap": gap,
        "mark_size": mark.size,
    }


def decoded_equal(expected: Path, actual: Path, Image: Any) -> tuple[bool, str]:
    if not expected.exists():
        return False, "committed file is missing"
    with Image.open(expected) as expected_image, Image.open(actual) as actual_image:
        if expected_image.format != actual_image.format:
            return False, (
                f"format differs: {expected_image.format} != {actual_image.format}"
            )
        if expected_image.format == "ICO" or actual_image.format == "ICO":
            expected_sizes = sorted(expected_image.ico.sizes())
            actual_sizes = sorted(actual_image.ico.sizes())
            if expected_sizes != actual_sizes:
                return False, f"ICO frames differ: {expected_sizes} != {actual_sizes}"
            for size in expected_sizes:
                left = expected_image.ico.getimage(size).convert("RGBA")
                right = actual_image.ico.getimage(size).convert("RGBA")
                if left.size != right.size or left.tobytes() != right.tobytes():
                    return False, f"ICO frame {size[0]}x{size[1]} differs"
            return True, ""

        left = expected_image.convert("RGBA")
        right = actual_image.convert("RGBA")
        if left.size != right.size:
            return False, f"size differs: {left.size} != {right.size}"
        if left.tobytes() != right.tobytes():
            return False, "pixels differ"
        return True, ""


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="re-render and compare decoded pixels with the committed assets",
    )
    args = parser.parse_args(argv)

    Image = load_pillow()
    tokens, pairs = load_brand()

    try:
        with Image.open(SOURCE_DIR / "orion-logo-dark.png") as image:
            dark = image.convert("RGBA")
        with Image.open(SOURCE_DIR / "orion-logo-light.png") as image:
            light = image.convert("RGBA")
    except OSError as error:
        print(f"error: cannot read source logos: {error}", file=sys.stderr)
        return 2

    sources = (dark, light)

    if args.check:
        with tempfile.TemporaryDirectory(prefix="orion-brand-") as temporary:
            rendered = Path(temporary)
            info = render_assets(rendered, sources, tokens, Image)
            print(
                f"mark crop: {info['mark_width']} x {info['mark_size'][1]} px "
                f"(gap {info['mark_gap'][0]}-{info['mark_gap'][1]} in "
                f"{info['source_size'][0]} px source; expected about 640)"
            )
            print_contrast_table(tokens, pairs)

            names = [
                "orion-logo-dark.png",
                "orion-logo-light.png",
                "orion-mark.png",
                "favicon.ico",
                "apple-touch-icon.png",
                "icon-192.png",
                "icon-512.png",
                "social-preview.png",
                "og-image.png",
            ]
            failures = 0
            for name in names:
                match, reason = decoded_equal(
                    OUTPUT_DIR / name, rendered / name, Image
                )
                if match:
                    print(f"ok   {name}")
                else:
                    failures += 1
                    print(f"FAIL {name}: {reason}", file=sys.stderr)
            if failures:
                print(
                    f"{failures} brand asset(s) differ; "
                    "run scripts/brand/build_assets.py to regenerate",
                    file=sys.stderr,
                )
                return 1
            print(f"all {len(names)} brand assets match")
            return 0

    info = render_assets(OUTPUT_DIR, sources, tokens, Image)
    print(
        f"mark crop: {info['mark_width']} x {info['mark_size'][1]} px "
        f"(gap {info['mark_gap'][0]}-{info['mark_gap'][1]} in "
        f"{info['source_size'][0]} px source; expected about 640)"
    )
    print_contrast_table(tokens, pairs)
    print(f"wrote brand assets to {OUTPUT_DIR}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
