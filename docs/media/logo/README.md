# Orion brand assets

Everything in this directory except `source/` is generated from the two
master PNGs in `source/` by one deterministic script:

```sh
python3 scripts/brand/build_assets.py          # regenerate in place
python3 scripts/brand/build_assets.py --check  # compare decoded pixels, exit 1 on drift
```

The script uses Pillow only, resizes with LANCZOS, splits the mark at the
transparent gap before the `r` (643 px of the 1715 px source), and composes the
social cards on deep ink `#252422` with the dark lockup at 60% of the card
width. Palette tokens and their usage rules live in
[`scripts/brand/brand.toml`](../../../scripts/brand/brand.toml); the script
prints a WCAG 2.x contrast table for the pairs the UI uses.

## Asset table

| Asset | Size | Format | Used in |
| --- | --- | --- | --- |
| `source/orion-logo-dark.png` | 1715 × 576 | PNG, RGBA | Master light-on-dark lockup. Generator input, not shipped. |
| `source/orion-logo-light.png` | 1715 × 576 | PNG, RGBA | Master dark-on-light lockup. Generator input, not shipped. |
| `orion-logo-dark.png` | 1715 × 576 | PNG, RGBA | Dark-background hero and header lockup on the website, README and docs. |
| `orion-logo-light.png` | 1715 × 576 | PNG, RGBA | Light-background hero and header lockup, print and press kits. |
| `orion-mark.png` | 643 × 576 | PNG, RGBA | Mark-only uses: avatars, decals, slide footers and transparent overlays. |
| `favicon.ico` | 16, 32, 48 and 64 px frames | ICO, RGBA | Browser tab and bookmark icon on the website and docs. |
| `apple-touch-icon.png` | 180 × 180 | PNG, RGBA | iOS home-screen shortcut and Safari pinned tab. |
| `icon-192.png` | 192 × 192 | PNG, RGBA | Web app manifest icon (Android and small PWA surfaces). |
| `icon-512.png` | 512 × 512 | PNG, RGBA | Web app manifest icon (large PWA surface, stores and previews). |
| `social-preview.png` | 1200 × 630 | PNG, RGBA | Repository social preview and website share card. |
| `og-image.png` | 1200 × 630 | PNG, RGBA | `og:image` / Twitter card image for link unfurls. |

The social and Open Graph cards have identical content by design: the dark
lockup centred at 60% width (720 px) on a deep-ink canvas. The icon-family
assets place the mark on deep ink so the flame and taupe stay readable on both
light and dark browser chrome.

## Colour rules

Use the tokens exactly as defined; do not tint, gradient or lower their
opacity. The short version:

- Flame is an accent only (brackets, dot, highlights) and never colours body
  text.
- Off-white is body text and the wordmark on deep ink.
- Taupe is secondary text and hairlines on deep ink.
- Ink is body text and the wordmark on off-white.
- Deep ink is the dark canvas, never body text.
- Mid is for non-text dividers, disabled strokes and large secondary labels
  only; it does not clear normal-text AA on off-white.

Run the generator to print the full contrast table.
