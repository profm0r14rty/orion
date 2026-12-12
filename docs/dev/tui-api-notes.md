# TUI dependency API notes

Verified on 2026-12-09 against the sources Cargo actually fetched.

| Crate | Version | Source read |
| --- | --- | --- |
| `ratatui` | 0.30.2 | `~/.cargo/registry/src/index.crates.io-*/ratatui-0.30.2/` |
| `ratatui-core` | 0.1.2 | `.../ratatui-core-0.1.2/` (re-exported by `ratatui`) |
| `ratatui-widgets` | 0.3.2 | `.../ratatui-widgets-0.3.2/` (re-exported by `ratatui`) |
| `ratatui-crossterm` | 0.1.2 | `.../ratatui-crossterm-0.1.2/` (re-exported by `ratatui`) |
| `crossterm` | 0.29.0 | `.../crossterm-0.29.0/` |
| `tachyonfx` | 0.25.3 | `.../tachyonfx-0.25.3/` |
| `terminal-colorsaurus` | 1.0.3 | `.../terminal-colorsaurus-1.0.3/` |

Cargo setup in `crates/orion-scan/Cargo.toml`:

- `default = ["tui"]`
- `tui = ["dep:ratatui", "dep:crossterm", "dep:tachyonfx", "dep:terminal-colorsaurus"]`
- `ratatui` is used with `default-features = false` and features `crossterm`, `underline-color`.
- `ratatui-crossterm 0.1.2` selects `crossterm_0_29` by default (its `default = ["crossterm_0_29", "underline-color"]`), so `cargo tree -p orion-scan -i crossterm` shows a single `crossterm v0.29.0` shared by `orion-scan` and `ratatui-crossterm`.

## 1. ratatui

### Initialising and restoring the terminal

Exact names and signatures in `ratatui` 0.30.2 (re-exported at the crate root from `ratatui::init`):

```rust
pub type DefaultTerminal = Terminal<CrosstermBackend<Stdout>>;

pub fn run<F, R>(f: F) -> R
where
    F: FnOnce(&mut DefaultTerminal) -> R;

pub fn init() -> DefaultTerminal;
pub fn try_init() -> io::Result<DefaultTerminal>;

pub fn init_with_options(options: TerminalOptions) -> DefaultTerminal;
pub fn try_init_with_options(options: TerminalOptions) -> io::Result<DefaultTerminal>;

pub fn restore();
pub fn try_restore() -> io::Result<()>;
```

Behaviour, copied from `init.rs`:

- `init`/`try_init` call `set_panic_hook()`, `enable_raw_mode()`, `execute!(stdout(), EnterAlternateScreen)`, then `Terminal::new(CrosstermBackend::new(stdout()))`.
- `init` panics on failure (`expect("failed to initialize terminal")`); `try_init` returns `io::Result`.
- `init_with_options` does **not** enter the alternate screen; it only enables raw mode and installs the panic hook.
- `restore` disables raw mode first, then leaves the alternate screen. `restore` prints a failure to stderr and ignores it; `try_restore` returns the error.

Manual construction is also available:

```rust
pub const fn CrosstermBackend::new(writer: W) -> Self;
pub fn Terminal::new(backend: B) -> Result<Self, B::Error>;
pub fn Terminal::with_options(backend: B, options: TerminalOptions) -> Result<Self, B::Error>;
```

`TerminalOptions` is `{ viewport: Viewport }`, with `Viewport::{Fullscreen, Inline(u16), Fixed(Rect)}`.

### `Terminal` and `Frame`

```rust
pub fn Terminal::draw<F>(&mut self, render_callback: F) -> Result<CompletedFrame<'_>, B::Error>
where
    F: FnOnce(&mut Frame);

pub fn Terminal::try_draw<F, E>(&mut self, render_callback: F) -> Result<CompletedFrame<'_>, B::Error>
where
    F: FnOnce(&mut Frame) -> Result<(), E>,
    E: Into<B::Error>;

pub fn Terminal::size(&self) -> Result<Size, B::Error>;
pub fn Terminal::clear(&mut self) -> Result<(), B::Error>;
pub fn Terminal::resize(&mut self, area: Rect) -> Result<(), B::Error>;
pub fn Terminal::autoresize(&mut self) -> Result<(), B::Error>;

pub const fn Frame::area(&self) -> Rect;
pub fn Frame::render_widget<W: Widget>(&mut self, widget: W, area: Rect);
pub fn Frame::render_stateful_widget<W>(&mut self, widget: W, area: Rect, state: &mut W::State)
where
    W: StatefulWidget;
pub fn Frame::set_cursor_position<P: Into<Position>>(&mut self, position: P);
```

`Frame::area()` is the rectangle to lay out against; it does not change during one render callback. `Size` has public `width: u16` and `height: u16`. `CompletedFrame` exposes `buffer: &Buffer`, `area: Rect`, `count: usize`.

### `Layout` and `Constraint`

```rust
pub fn Layout::new<I>(direction: Direction, constraints: I) -> Self
where
    I: IntoIterator,
    I::Item: Into<Constraint>;

pub fn Layout::vertical<I>(constraints: I) -> Self
where
    I: IntoIterator,
    I::Item: Into<Constraint>;

pub fn Layout::horizontal<I>(constraints: I) -> Self
where
    I: IntoIterator,
    I::Item: Into<Constraint>;

pub fn Layout::split(&self, area: Rect) -> Rc<[Rect]>; // public alias is private, underlying type is Rc<[Rect]>
pub fn Layout::areas<const N: usize>(&self, area: Rect) -> [Rect; N]; // panics if N is wrong
pub fn Layout::split_with_spacers(&self, area: Rect) -> (Rc<[Rect]>, Rc<[Rect]>);
```

`Constraint` variants: `Min(u16)`, `Max(u16)`, `Length(u16)`, `Percentage(u16)`, `Ratio(u32, u32)`, `Fill(u16)`. `Direction::{Horizontal, Vertical}`.

### `Block`, `Paragraph`, `Clear`

```rust
pub const fn Block::new() -> Self;
pub const fn Block::bordered() -> Self;
pub fn Block::title<T>(self, title: T) -> Self where T: Into<Line<'a>>;
pub fn Block::title_top<T: Into<Line<'a>>>(self, title: T) -> Self;
pub fn Block::title_bottom<T: Into<Line<'a>>>(self, title: T) -> Self;
pub fn Block::border_style<S: Into<Style>>(self, style: S) -> Self;
pub fn Block::style<S: Into<Style>>(self, style: S) -> Self;
pub const fn Block::borders(self, flag: Borders) -> Self;
pub const fn Block::border_type(self, border_type: BorderType) -> Self;
pub const fn Block::padding(self, padding: Padding) -> Self;

pub fn Paragraph::new<T>(text: T) -> Self where T: Into<Text<'a>>;
pub fn Paragraph::block(self, block: Block<'a>) -> Self;
pub fn Paragraph::style<S: Into<Style>>(self, style: S) -> Self;
pub const fn Paragraph::wrap(self, wrap: Wrap) -> Self;
pub const fn Paragraph::scroll(self, offset: (Vertical, Horizontal)) -> Self;
pub const fn Paragraph::alignment(self, alignment: Alignment) -> Self;
```

`Clear` is a unit struct rendered as `frame.render_widget(Clear, area)` before drawing a popup. It only resets cells; it cannot clear the terminal on the first render (use `Terminal::clear` for that).

### `Table` and `TableState`

```rust
pub fn Table::new<R, C>(rows: R, widths: C) -> Self
where
    R: IntoIterator,
    R::Item: Into<Row<'a>>,
    C: IntoIterator,
    C::Item: Into<Constraint>;

pub fn Table::header(self, header: Row<'a>) -> Self;
pub fn Table::footer(self, footer: Row<'a>) -> Self;
pub fn Table::widths<I>(self, widths: I) -> Self where I: IntoIterator, I::Item: Into<Constraint>;
pub const fn Table::column_spacing(self, spacing: u16) -> Self;
pub fn Table::block(self, block: Block<'a>) -> Self;
pub fn Table::style<S: Into<Style>>(self, style: S) -> Self;
pub fn Table::row_highlight_style<S: Into<Style>>(self, highlight_style: S) -> Self;
pub fn Table::highlight_symbol<T: Into<Text<'a>>>(self, highlight_symbol: T) -> Self;
pub const fn Table::highlight_spacing(self, value: HighlightSpacing) -> Self;

pub const fn TableState::new() -> Self;
pub const fn TableState::select(&mut self, index: Option<usize>);
pub const fn TableState::selected(&self) -> Option<usize>;
pub const fn TableState::offset(&self) -> usize;
pub const fn TableState::offset_mut(&mut self) -> &mut usize;
pub fn TableState::select_next(&mut self);
pub fn TableState::select_previous(&mut self);
pub fn TableState::with_selected<T>(self, selected: T) -> Self where T: Into<Option<usize>>;
```

`Row::new<T>(cells: T)` and `Cell::new<T>(content: T)` are the usual constructors. Render with:

```rust
frame.render_stateful_widget(table, area, &mut table_state);
```

### `Tabs`

```rust
pub fn Tabs::new<Iter>(titles: Iter) -> Self
where
    Iter: IntoIterator,
    Iter::Item: Into<Line<'a>>;

pub fn Tabs::select<T: Into<Option<usize>>>(self, selected: T) -> Self;
pub fn Tabs::highlight_style<S: Into<Style>>(self, highlight_style: S) -> Self;
pub fn Tabs::divider<T>(self, divider: T) -> Self where T: Into<Span<'a>>;
pub fn Tabs::padding<T, U>(self, left: T, right: U) -> Self
where
    T: Into<Line<'a>>,
    U: Into<Line<'a>>;
```

`Tabs::new` defaults `selected` to `Some(0)` when there is at least one title.

### `LineGauge`

```rust
pub fn LineGauge::ratio(self, ratio: f64) -> Self;
pub fn LineGauge::label<T>(self, label: T) -> Self where T: Into<Line<'a>>;
pub const fn LineGauge::line_set(self, set: symbols::line::Set<'a>) -> Self;
pub const fn LineGauge::filled_symbol(self, symbol: &'a str) -> Self;
pub const fn LineGauge::unfilled_symbol(self, symbol: &'a str) -> Self;
pub fn LineGauge::style<S: Into<Style>>(self, style: S) -> Self;
pub fn LineGauge::gauge_style<S: Into<Style>>(self, style: S) -> Self;
pub fn LineGauge::filled_style<S: Into<Style>>(self, style: S) -> Self;
pub fn LineGauge::unfilled_style<S: Into<Style>>(self, style: S) -> Self;
pub fn LineGauge::block(self, block: Block<'a>) -> Self;
```

Construct with `LineGauge::default()`. The label is left-aligned only.

### `Scrollbar`

```rust
pub const fn Scrollbar::new(orientation: ScrollbarOrientation) -> Self;
pub const fn Scrollbar::thumb_symbol(self, thumb_symbol: &'a str) -> Self;
pub const fn Scrollbar::track_symbol(self, track_symbol: Option<&'a str>) -> Self;
pub const fn Scrollbar::begin_symbol(self, begin_symbol: Option<&'a str>) -> Self;
pub const fn Scrollbar::end_symbol(self, end_symbol: Option<&'a str>) -> Self;
pub fn Scrollbar::thumb_style<S: Into<Style>>(self, thumb_style: S) -> Self;
pub fn Scrollbar::track_style<S: Into<Style>>(self, track_style: S) -> Self;

pub const fn ScrollbarState::new(content_length: usize) -> Self;
pub const fn ScrollbarState::position(self, position: usize) -> Self;
pub const fn ScrollbarState::content_length(self, content_length: usize) -> Self;
pub const fn ScrollbarState::viewport_content_length(self, viewport_content_length: usize) -> Self;
pub const fn ScrollbarState::prev(&mut self);
pub fn ScrollbarState::next(&mut self);
pub const fn ScrollbarState::first(&mut self);
pub const fn ScrollbarState::last(&mut self);
```

`ScrollbarOrientation::{VerticalRight, VerticalLeft, HorizontalBottom, HorizontalTop}`. `ScrollbarState` is a `StatefulWidget` state: render with `frame.render_stateful_widget(scrollbar, area, &mut state)`.

### `Buffer`, `TestBackend`, and insta snapshots

`Buffer` itself does **not** implement `Display` in ratatui-core 0.1.2. Relevant API:

```rust
pub const fn Buffer::area(&self) -> &Rect;   // note: reference, not Rect
pub fn Buffer::content(&self) -> &[Cell];
pub fn Buffer::cell<P: Into<Position>>(&self, position: P) -> Option<&Cell>;
pub fn Buffer::with_lines<'a, Iter>(lines: Iter) -> Self
where
    Iter: IntoIterator,
    Iter::Item: Into<Line<'a>>;
// Buffer implements Index<P: Into<Position>> with Output = Cell
pub fn Cell::symbol(&self) -> &str;
```

`TestBackend` API:

```rust
pub fn TestBackend::new(width: u16, height: u16) -> Self;
pub fn TestBackend::with_lines<'line, Lines>(lines: Lines) -> Self;
pub fn TestBackend::buffer(&self) -> &Buffer;
pub fn TestBackend::resize(&mut self, width: u16, height: u16);
pub fn TestBackend::assert_buffer(&self, expected: &Buffer);
pub fn TestBackend::assert_buffer_lines<'line, Lines>(&self, expected: Lines);
```

`TestBackend` **does** implement `Display`; its `fmt` calls a private `buffer_view` that prints each row as a quoted string followed by a newline (e.g. `"Hello     "\n`). That is the only built-in "Buffer to string" conversion.

For a plain, unquoted snapshot, build the string from the public buffer API:

```rust
fn buffer_to_string(buffer: &Buffer) -> String {
    let area = *buffer.area();
    let mut out = String::with_capacity((area.width as usize + 1) * area.height as usize);
    for y in 0..area.height {
        for x in 0..area.width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

// insta:
insta::assert_snapshot!(buffer_to_string(backend.buffer()));
```

Using the backend directly also works because `Display` is implemented:

```rust
insta::assert_snapshot!(backend.to_string());
```

## 2. crossterm

### `Event`, `KeyEvent`, `MouseEvent`, `Resize`

```rust
pub enum Event {
    FocusGained,
    FocusLost,
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String), // cfg(feature = "bracketed-paste"), on by default
    Resize(u16, u16), // columns, rows
}

pub struct KeyEvent {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
    pub kind: KeyEventKind,
    pub state: KeyEventState,
}

pub enum KeyEventKind { Press, Repeat, Release }

pub const fn KeyEvent::new(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent;
pub const fn KeyEvent::new_with_kind(code: KeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> KeyEvent;
pub fn KeyEvent::is_press(&self) -> bool;
pub fn Event::is_key_press(&self) -> bool;

pub struct MouseEvent {
    pub kind: MouseEventKind,
    pub column: u16,
    pub row: u16,
    pub modifiers: KeyModifiers,
}

pub enum MouseEventKind {
    Down(MouseButton),
    Up(MouseButton),
    Drag(MouseButton),
    Moved,
    ScrollDown,
    ScrollUp,
    ScrollLeft,
    ScrollRight,
}

pub enum MouseButton { Left, Right, Middle }
```

Windows note (verified from the `KeyEvent::kind` field docs in `crossterm-0.29.0/src/event.rs`): `kind` is

- **always set on Windows**, and
- only set on Unix when `KeyboardEnhancementFlags::REPORT_EVENT_TYPES` has been pushed.

Therefore a key match must filter press events on every platform, otherwise Windows also delivers release/repeat-looking events:

```rust
match event {
    Event::Key(key) if key.kind == KeyEventKind::Press => { /* handle */ }
    _ => {}
}
```

`Event::is_key_press()` performs exactly that `KeyEventKind::Press` check.

### `poll` and `read`

```rust
pub fn poll(timeout: Duration) -> std::io::Result<bool>;
pub fn read() -> std::io::Result<Event>;
```

`poll(Duration::ZERO)` returns immediately; `poll(Duration::from_millis(50))` waits up to the timeout. If `poll` returns `Ok(true)`, `read` is guaranteed not to block. `read` blocks until an event is available.

## 3. tachyonfx

### Effects and durations

All constructors return `tachyonfx::Effect`.

```rust
pub fn fade_to_fg<T: Into<EffectTimer>, C: Into<Color>>(fg: C, timer: T) -> Effect;
pub fn fade_from_fg<T: Into<EffectTimer>, C: Into<Color>>(fg: C, timer: T) -> Effect;
pub fn fade_to<T: Into<EffectTimer>, C: Into<Color>>(fg: C, bg: C, timer: T) -> Effect;
pub fn fade_from<T: Into<EffectTimer>, C: Into<Color>>(fg: C, bg: C, timer: T) -> Effect;

pub fn sweep_in<T: Into<EffectTimer>, C: Into<Color>>(
    direction: Motion,
    gradient_length: u16,
    randomness: u16,
    faded_color: C,
    timer: T,
) -> Effect;
pub fn sweep_out<T: Into<EffectTimer>, C: Into<Color>>(/* same arguments */) -> Effect;

pub fn slide_in<T: Into<EffectTimer>, C: Into<Color>>(
    direction: Motion,
    gradient_length: u16,
    randomness: u16,
    color_behind_cells: C,
    timer: T,
) -> Effect;
pub fn slide_out<T: Into<EffectTimer>, C: Into<Color>>(/* same arguments */) -> Effect;

pub fn coalesce<T: Into<EffectTimer>>(timer: T) -> Effect;
pub fn coalesce_from<T: Into<EffectTimer>>(style: Style, timer: T) -> Effect;
pub fn dissolve<T: Into<EffectTimer>>(timer: T) -> Effect;
pub fn dissolve_to<T: Into<EffectTimer>>(style: Style, timer: T) -> Effect;

pub fn hsl_shift<T: Into<EffectTimer>>(
    hsl_fg_change: Option<[f32; 3]>,
    hsl_bg_change: Option<[f32; 3]>,
    timer: T,
) -> Effect; // panics if both are None

pub fn hsl_shift_fg<T: Into<EffectTimer>>(hsl_fg_change: [f32; 3], timer: T) -> Effect;
```

`Motion::{LeftToRight, RightToLeft, UpToDown, DownToUp}`.

`EffectTimer` accepts plain milliseconds because of `From<u32>`:

```rust
pub fn EffectTimer::from_ms(duration: u32, interpolation: Interpolation) -> Self;
pub fn EffectTimer::new(duration: Duration, interpolation: Interpolation) -> Self;
// u32, (u32, Interpolation), Duration and (Duration, Interpolation) implement Into<EffectTimer>
```

**Duration type:** with the default features used here (`std`, `dsl`, no `std-duration`), `tachyonfx::Duration` is its own millisecond struct, not `std::time::Duration`:

```rust
pub const fn Duration::from_millis(milliseconds: u32) -> Self;
pub const fn Duration::from_secs(seconds: u32) -> Self;
pub fn Duration::as_millis(self) -> u32;
// From<std::time::Duration> is implemented when the std feature is on
```

### Combining effects

```rust
pub fn sequence(effects: &[Effect]) -> Effect;
pub fn parallel(effects: &[Effect]) -> Effect;
```

`sequence` runs its children one after another, forwarding overflow time. `parallel` runs them together and reports done when all children are done; shorter children are offset so they finish at the same time as the longest child.

### Processing a buffer each frame

```rust
pub fn Effect::process(
    &mut self,
    duration: Duration,
    buf: &mut Buffer,
    area: Rect,
) -> Option<Duration>; // Some(overflow) when done, None while still running

pub fn Effect::done(&self) -> bool;
pub fn Effect::running(&self) -> bool;
```

Per-frame usage:

```rust
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tachyonfx::{fx, Duration, Effect, Motion};

let mut effect: Effect = fx::sequence(&[
    fx::fade_from_fg(ratatui::style::Color::Black, 300),
    fx::parallel(&[
        fx::sweep_in(Motion::LeftToRight, 8, 0, ratatui::style::Color::Black, 600),
        fx::hsl_shift_fg([120.0, 25.0, 25.0], 600),
    ]),
]);

fn tick(effect: &mut Effect, elapsed: std::time::Duration, buffer: &mut Buffer, area: Rect) {
    let _overflow = effect.process(Duration::from(elapsed), buffer, area);
    if effect.done() {
        // stop applying it
    }
}
```

`Effect::done()` can be checked before or after `process`; a finished effect stays finished until reset/reversed. The effect mutates the already-rendered `Buffer`, so render widgets first, then process the effect against the same buffer, every frame.

## 4. terminal-colorsaurus

There is **no `ColorScheme` type in terminal-colorsaurus 1.0.3**. The verified result types are `ThemeMode` and `ColorPalette`.

```rust
pub fn theme_mode(options: QueryOptions) -> Result<ThemeMode>;
pub fn color_palette(options: QueryOptions) -> Result<ColorPalette>;
pub fn foreground_color(options: QueryOptions) -> Result<Color>;
pub fn background_color(options: QueryOptions) -> Result<Color>;

pub enum ThemeMode { Dark, Light }

pub struct ColorPalette {
    pub foreground: Color,
    pub background: Color,
}
impl ColorPalette { pub fn theme_mode(&self) -> ThemeMode; }

pub struct Color { pub r: u16, pub g: u16, pub b: u16 }
impl Color {
    pub fn rgb(r: u16, g: u16, b: u16) -> Self;
    pub fn perceived_lightness(&self) -> f32; // 0.0 black .. 1.0 white
    pub fn scale_to_8bit(&self) -> (u8, u8, u8);
}

pub type Result<T> = std::result::Result<T, Error>;

#[non_exhaustive]
pub struct QueryOptions {
    pub timeout: std::time::Duration, // default 1 s
}
```

`QueryOptions` is `#[non_exhaustive]`, so it cannot be built with a struct literal from another crate. Mutate the default instead:

```rust
let mut options = terminal_colorsaurus::QueryOptions::default();
options.timeout = std::time::Duration::from_millis(250);
let mode = terminal_colorsaurus::theme_mode(options)?;
```

Timeout behaviour:

- `QueryOptions::default().timeout` is 1 second.
- The library first uses feature detection; terminals that do not support `OSC 10`/`OSC 11` are normally recognised without waiting for the full timeout.
- If no response arrives in time, the call fails with `Error::Timeout(std::time::Duration)`; the error message is `operation did not complete within <timeout>`.
- `color_palette` sends both queries in one operation and applies the same single timeout budget to the exchange. The timeout is also the remaining budget for reads (the reader subtracts elapsed time from the original timeout).
- `Error` is `#[non_exhaustive]` with variants `Io(io::Error)`, `Parse(Vec<u8>)`, `Timeout(Duration)`, and `UnsupportedTerminal(UnsupportedTerminalError)`.

## Reference: `_ref/climb-tui/src/terminal.rs`

Read in full; the following parts are CLIMB-specific and must not be copied into Orion unchanged:

| Part | Why it is CLIMB-specific |
| --- | --- |
| `use anyhow::{Context, Result};` and `?`-based return types | CLIMB uses `anyhow`; Orion has its own error model and must not add `anyhow` for this. |
| `install_signal_handlers()` using `signal_hook::iterator::Signals` and `SIGINT`/`SIGTERM`/`SIGHUP` | Adds a `signal-hook` dependency and a dedicated `"climb-tui-signals"` thread. The signal policy is CLIMB's. |
| `PanicExit::Exit` and `std::process::exit(101)` | The comment explains it exists because CLIMB's dashboard cannot reliably join its input thread after the panic hook changes terminal mode. That is a dashboard-specific decision. |
| `install_panic_hook(exit)` / `panic_hook_installed()` | Installs a process-wide hook with a CLIMB-specific `PanicExit` policy. Ratatui already installs its own restoring hook via `init`/`try_init`. |
| The module docs' references to "dashboard" and the guard's mouse-capture comment | Wording and UI policy belong to CLIMB, not to Orion. |

Generic parts worth reusing, independently of CLIMB:

- `enable_raw_mode()` + `execute!(stdout(), EnterAlternateScreen)` on entry, with raw mode rolled back if entering the alternate screen fails.
- `TerminalGuard { active: bool }` with idempotent `restore()` and `Drop` calling `execute!(stdout(), LeaveAlternateScreen, Show)` then `disable_raw_mode()`.
- `PanicExit::Unwind`-style tests and the `active` flag checks; these do not depend on CLIMB.
