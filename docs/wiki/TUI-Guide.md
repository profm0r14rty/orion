# TUI guide

When to use the interactive dashboard, what every screen and tab shows, and how to keep it accessible.

## When to use it

`orion tui` is for exploring a scan: it starts the same engine as `orion scan`, then lets you move through findings, group them by algorithm or file, and re-score them with Mosca what-if sliders. It needs an interactive terminal on both standard input and standard output, so use `orion scan` in scripts and CI.

`orion tui PATH` scans a directory or an explicit `https://` Git URL. `orion tui --demo` opens the bundled sample. `--theme auto|dark|light` chooses the starting palette.

## Screens

The recording below shows the splash, the scanning screen and the dashboard.

![Orion TUI recording: splash, scanning screen and dashboard](https://raw.githubusercontent.com/profm0r14rty/orion/rust/docs/media/orion-tui.gif)

### Splash

The launch splash is a 1.6-second animated lockup: the constellation, the `{o}rion.` artwork, the tagline and the version. `Enter` starts a scan of the target and `d` scans the demo. A key or click skips the splash, except `q` and `Ctrl-C`, which quit. With motion off the splash is skipped and the state starts on the scanning screen.

### Scanning

The scanning screen appears after 150 ms, so a fast scan does not flash. It shows a progress gauge with `done / total files`, elapsed time and files per second; progress events carry counts only, never file names. `Esc` cancels the scan and ends the session with the interrupt status; `q` quits. `r` retries the scan and `b` returns to the start while the scanning screen is active.

### Dashboard

The dashboard has a header with the target, file count, duration, theme and the `N findings, M quantum-vulnerable` counts; a risk panel; a tab bar; the active tab's body; and a hint line that lists only the keys the active tab answers to. It uses wide, medium and narrow layouts and shows a resize message below 60 columns by 18 rows.

![Orion dashboard, dark theme](https://raw.githubusercontent.com/profm0r14rty/orion/rust/docs/media/orion-dashboard-dark.png)

![Orion dashboard, light theme](https://raw.githubusercontent.com/profm0r14rty/orion/rust/docs/media/orion-dashboard-light.png)

## Tabs

### Findings

Findings is the default tab. The table shows `RISK`, `ALGORITHM`, `WHERE`, `KEY` and `NIST TARGET`; `NIST TARGET` drops when the table would leave `WHERE` too narrow. The left risk panel counts each risk level and the most common families. The detail pane shows the selected finding's algorithm and key size, risk badge, `path:line:column`, method/context/confidence, Mosca `X`, `Y` and `Z` with the urgency ratio, and the surrounding source. `j` and `k` move, `g` and `G` jump to the ends, `f` cycles the risk filter (`all`, `high+`, `critical`, `safe`), `s` cycles the sort order (`risk`, `path`, `algorithm`), `/` opens the filter editor, `Enter` opens the detail pane in the narrow layout, and `e` opens the export picker.

### Algorithms

Algorithms groups the active findings by algorithm. The columns are `ALGORITHM`, `FAMILY`, `COUNT`, `WORST RISK`, `QUANTUM-VULNERABLE` and `NIST TARGET`. Selecting a row shows that algorithm's instances in the right-hand pane; `Enter` jumps to Findings with the algorithm as the column filter. The list follows the dashboard's `/` search text.

### Files

Files groups the active findings by path. The columns are `PATH` (middle-truncated), `WORST`, `COUNT`, `LANGUAGE` and a heat bar scaled to the largest count in the table. Selecting a row shows that file's findings in the right-hand pane; `Enter` jumps to Findings filtered to that path. Paths are scan-root-relative and use forward slashes. The list follows the dashboard's `/` search text.

### Mosca what-if

The Mosca tab is the what-if view. Two sliders set the shelf life (Y) and the migration time (X); `Left` and `Right` change the focused slider by one year, `Shift-Left` and `Shift-Right` by five, `0` resets both and `Up`/`Down` move focus. Below the sliders, risk-level counts show the values before and after, the first ten findings whose level moved are listed, and the selected finding gets an urgency meter with ticks at 0.5, 0.8 and 1.0. The sliders call the same risk engine as the CLI year flags, so the what-if view cannot drift from `orion scan`.

### Rules

Rules lists the loaded rule pack. The columns are `ID`, `NAME`, `FAMILY`, `PATTERNS` (compiled language patterns) and `HITS` (findings attributed to the rule by this scan). The pane below shows the selected rule's recommendation, FIPS reference, rationale, latency note, migration note and embedded test-snippet count. `/` filters the list; `Enter` is inert here.

## Themes and palette

`--theme auto|dark|light` sets the starting theme. `t` cycles auto → dark → light. `auto` asks the terminal for its light or dark scheme and falls back to dark when the terminal does not answer. The dark theme is the brand palette on deep ink; the light theme re-balances the same brand constants for off-white.

| Token | Dark | Light | Used for |
| --- | --- | --- | --- |
| `bg` | `#252422` | `#FFFCF2` | screen background |
| `surface` | `#403D39` | `#FCF9EF` | raised surface |
| `surface_hi` | `#262422` | `#FFFDF4` | selected rows and bar tracks |
| `panel` | `#2C2A28` | `#FDFAF0` | panel and card background |
| `border` | `#979187` | `#8A847A` | hairlines and block borders |
| `text` | `#FFFCF2` | `#403D39` | body text |
| `muted` | `#CCC5B9` | `#65615A` | secondary text |
| `subtle` | `#B2ABA0` | `#726D65` | tertiary text and disabled labels |
| `accent` | `#EB5E28` | `#EB5E28` | flame accent, graphics and headings |
| `accent_text` | `#252422` | `#252422` | text on an accent background |

Risk colours follow the same warm ramp. They are tuned for the canvas, where every risk word clears the body-text contrast floor; on panels and raised surfaces they are held to the graphics floor.

| Risk | Dark | Light |
| --- | --- | --- |
| critical | `#EB5E28` | `#BC4B20` |
| high | `#F2A33A` | `#A8650F` |
| medium | `#D8C58A` | `#7D6B2E` |
| low | `#9AA5A0` | `#5C6B66` |
| safe | `#8FB69C` | `#3F7A5A` |

## Motion and accessibility

- `--no-motion` turns animation off and skips the splash. `ORION_REDUCED_MOTION=1` does the same. `ORION_ANIM=0` also disables animation, and `m` toggles motion at runtime.
- Motion also requires standard output to be a terminal and colour to be available; a pipe or a no-colour terminal gets the settled frame.
- `ORION_ASCII=1` switches every glyph to ASCII: `[x]`, `[!]`, `[*]`, `[-]`, `[ok]`, `#` and `-` for bars, and `>` for the pointer. A locale that does not advertise UTF-8 forces the same path.
- `NO_COLOR` (set to a non-empty value) or `--no-color` removes colour. With no colour the UI falls back to bold, dim, underline and reverse, never to colour alone.
- Every text pair clears 4.5:1 contrast and every graphics pair clears 3:1 in both themes.

## Keymap

The table is generated from `crates/orion-scan/src/tui/keymap.rs`.

{{keymap}}

Some rows in the table are reserved bindings, not active behaviour in this build: `h` (recent scans), `Ctrl-O` (browse folders), `y` (copy `file:line`) and `Ctrl-P` (command palette) are bound and documented but have no effect. The keymap is the single source of truth for what is bound; the footer on each tab lists only the keys that tab acts on.

## Troubleshooting

- **`orion tui needs an interactive terminal`** — both standard input and standard output must be a terminal. Run it from a real terminal, not from a pipe or a CI step; the command exits 2.
- **The screen says it is too small** — the dashboard needs at least 60 columns and 18 rows. Enlarge the terminal or reduce the font size.
- **Boxes instead of bars on Windows** — the console font lacks the block glyphs. Set `ORION_ASCII=1`, or use Windows Terminal, whose default font includes them.
- **The colours are wrong** — set `--theme dark` or `--theme light`; `auto` falls back to dark when the terminal does not answer. `NO_COLOR` and `--no-color` always win.
- **Animation will not stop** — pass `--no-motion`, set `ORION_REDUCED_MOTION=1`, or press `m`. The splash only exists when motion is on.
- **The scan failed** — the error screen shows the message and `q` quits. Start `orion tui` again to retry.
- **An export will not overwrite** — the picker asks before replacing an existing report. Choose another name or confirm the overwrite.
