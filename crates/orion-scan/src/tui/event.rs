//! A threaded event pump for `orion tui`.
//!
//! Deliberately not async: one thread polls crossterm with the tick interval
//! as its timeout, translating terminal input into [`AppEvent`]s and sending a
//! [`AppEvent::Tick`] whenever it wakes with nothing to read. The scan worker
//! ([`crate::tui::runner`]) pushes [`AppEvent::ScanProgress`],
//! [`AppEvent::ScanDone`] or [`AppEvent::ScanFailed`] through the cloneable
//! [`std::sync::mpsc::SyncSender`] from [`EventHandler::sender`]. The queue is
//! bounded: a flooded producer drops events instead of growing memory, and
//! ticks are droppable because the next one is one interval away. Dropping the
//! handler signals the thread and joins it, so shutdown is deterministic.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossterm::event::{
    self as crossterm_event, Event as CrosstermEvent, KeyEvent, KeyEventKind, MouseEvent,
};

/// Period between ticks on an idle terminal (~30 Hz, as in the E design).
pub const TICK_INTERVAL: Duration = Duration::from_millis(33);

/// How long an idle loop waits for input before checking the shutdown flag.
/// Nothing is redrawn when this expires: ticks only exist to advance effects.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(1);

/// The poll timeout for the pump thread: animation ticks while an effect is
/// running, a long quiet wait otherwise.
#[must_use]
pub const fn poll_timeout(active: bool) -> Duration {
    if active { TICK_INTERVAL } else { IDLE_TIMEOUT }
}

/// Upper bound on queued events; see the module docs for the drop policy.
const QUEUE_CAPACITY: usize = 256;

/// Most events read from the terminal in one wake-up. Held keys arrive in
/// bursts; a bounded batch keeps one burst from monopolising the pump.
const MAX_INPUT_BATCH: usize = 32;

/// Everything the state machine reacts to.
#[derive(Debug)]
pub enum AppEvent {
    /// A key press. Only `KeyEventKind::Press` events ever enter the pump:
    /// Windows reports releases and repeats too, and acting on them would
    /// double every binding.
    Key(KeyEvent),
    /// A mouse event (capture is owned by [`crate::tui::terminal::TerminalGuard`]).
    Mouse(MouseEvent),
    /// The terminal geometry changed: columns, then rows.
    Resize(u16, u16),
    /// The periodic frame clock.
    Tick,
    /// A running scan counted `done` files of `total`.
    ScanProgress { done: u64, total: u64 },
    /// The scan worker finished successfully, carrying the scored outcome.
    ScanDone(Box<crate::tui::runner::Outcome>),
    /// The scan worker stopped with a one-line, already printable message.
    ScanFailed(String),
    /// The export target does not exist and may be written without asking.
    ExportAllowed(std::path::PathBuf),
    /// The export target exists and the user must confirm an overwrite.
    ExportExists(std::path::PathBuf),
    /// The export write succeeded, with the byte size that was written.
    ExportWritten {
        /// The relative report file name.
        path: std::path::PathBuf,
        /// Bytes written.
        bytes: u64,
    },
    /// The export write failed with a one-line printable message.
    ExportFailed(String),
}

/// Translate one crossterm event. Key releases and repeats, paste and focus
/// reports are dropped at this boundary; only Press-key, mouse and resize
/// events reach the application.
fn translate(event: &CrosstermEvent) -> Option<AppEvent> {
    match event {
        CrosstermEvent::Key(key) if key.kind == KeyEventKind::Press => Some(AppEvent::Key(*key)),
        CrosstermEvent::Mouse(mouse) => Some(AppEvent::Mouse(*mouse)),
        CrosstermEvent::Resize(columns, rows) => Some(AppEvent::Resize(*columns, *rows)),
        _ => None,
    }
}

/// Owns the input/tick thread and the receiving end of the event channel.
pub struct EventHandler {
    rx: Receiver<AppEvent>,
    tx: SyncSender<AppEvent>,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    input: Option<JoinHandle<()>>,
}

impl EventHandler {
    /// Start the pump thread. `tick_rate` is the poll period used while the
    /// application reports an active effect; idle waits use [`IDLE_TIMEOUT`].
    #[must_use]
    pub fn start(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::sync_channel(QUEUE_CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(true));

        let input_tx = tx.clone();
        let input_stop = Arc::clone(&stop);
        let input_active = Arc::clone(&active);
        let input = thread::Builder::new()
            .name("orion-tui-input".to_string())
            .spawn(move || input_loop(tick_rate, &input_stop, &input_active, &input_tx))
            .ok();

        Self {
            rx,
            tx,
            stop,
            active,
            input,
        }
    }

    /// Build a pump without the crossterm thread, for unit tests; production
    /// always uses [`EventHandler::start`].
    #[cfg(test)]
    fn channel_only(capacity: usize) -> Self {
        let (tx, rx) = mpsc::sync_channel(capacity);
        Self {
            rx,
            tx,
            stop: Arc::new(AtomicBool::new(false)),
            active: Arc::new(AtomicBool::new(true)),
            input: None,
        }
    }

    /// Tell the input thread whether an effect is running. Inactive pumps wait
    /// up to [`IDLE_TIMEOUT`] without emitting a tick, so an idle dashboard
    /// neither wakes every 33 ms nor redraws anything.
    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::SeqCst);
    }

    /// A cloneable, bounded sender for worker threads to report through.
    #[must_use]
    pub fn sender(&self) -> SyncSender<AppEvent> {
        self.tx.clone()
    }

    /// Wait up to `timeout` for the next event.
    ///
    /// # Errors
    ///
    /// [`RecvTimeoutError::Timeout`] when no event arrives in time and
    /// [`RecvTimeoutError::Disconnected`] when the pump thread has exited.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<AppEvent, RecvTimeoutError> {
        self.rx.recv_timeout(timeout)
    }

    /// The next queued event without blocking.
    ///
    /// # Errors
    ///
    /// [`TryRecvError::Empty`] when nothing is queued and
    /// [`TryRecvError::Disconnected`] when the pump thread has exited.
    pub fn try_recv(&self) -> Result<AppEvent, TryRecvError> {
        self.rx.try_recv()
    }
}

/// The pump thread body: poll, drain one bounded batch, else tick when active.
fn input_loop(
    tick_rate: Duration,
    stop: &AtomicBool,
    active: &AtomicBool,
    tx: &SyncSender<AppEvent>,
) {
    while !stop.load(Ordering::SeqCst) {
        let timeout = if active.load(Ordering::SeqCst) {
            tick_rate
        } else {
            IDLE_TIMEOUT
        };
        match crossterm_event::poll(timeout) {
            Ok(true) => {
                for _ in 0..MAX_INPUT_BATCH {
                    let Ok(event) = crossterm_event::read() else {
                        return;
                    };
                    if let Some(app_event) = translate(&event) {
                        match tx.try_send(app_event) {
                            Ok(()) | Err(TrySendError::Full(_)) => {}
                            Err(TrySendError::Disconnected(_)) => return,
                        }
                    }
                    if !matches!(crossterm_event::poll(Duration::ZERO), Ok(true)) {
                        break;
                    }
                }
            }
            Ok(false) => {
                // An idle wait is not a tick: leave the screen untouched.
                if !active.load(Ordering::SeqCst) {
                    continue;
                }
                match tx.try_send(AppEvent::Tick) {
                    Ok(()) | Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => return,
                }
            }
            Err(_) => return,
        }
    }
}

impl Drop for EventHandler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.input.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers, MouseEventKind};

    fn key(code: KeyCode, kind: KeyEventKind) -> CrosstermEvent {
        CrosstermEvent::Key(KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind))
    }

    #[test]
    fn only_key_presses_are_translated() {
        assert!(matches!(
            translate(&key(KeyCode::Char('q'), KeyEventKind::Press)),
            Some(AppEvent::Key(_))
        ));
        assert!(translate(&key(KeyCode::Char('q'), KeyEventKind::Release)).is_none());
        assert!(translate(&key(KeyCode::Char('q'), KeyEventKind::Repeat)).is_none());
    }

    #[test]
    fn mouse_and_resize_pass_through_and_other_reports_are_dropped() {
        assert!(matches!(
            translate(&CrosstermEvent::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: 3,
                row: 4,
                modifiers: KeyModifiers::NONE,
            })),
            Some(AppEvent::Mouse(_))
        ));
        assert!(matches!(
            translate(&CrosstermEvent::Resize(120, 40)),
            Some(AppEvent::Resize(120, 40))
        ));
        assert!(
            translate(&CrosstermEvent::Paste("text".to_string())).is_none(),
            "bracketed paste must not reach the state machine"
        );
        assert!(translate(&CrosstermEvent::FocusGained).is_none());
        assert!(translate(&CrosstermEvent::FocusLost).is_none());
    }

    #[test]
    fn worker_events_are_delivered_in_order() {
        let handler = EventHandler::channel_only(QUEUE_CAPACITY);
        let sender = handler.sender();
        sender
            .send(AppEvent::ScanProgress { done: 7, total: 9 })
            .expect("an open queue accepts events");
        sender
            .send(AppEvent::ScanFailed("disk gone".to_string()))
            .expect("an open queue accepts events");

        match handler
            .recv_timeout(Duration::from_secs(1))
            .expect("progress")
        {
            AppEvent::ScanProgress { done, total } => assert_eq!((done, total), (7, 9)),
            other => panic!("unexpected first event: {other:?}"),
        }
        match handler
            .recv_timeout(Duration::from_secs(1))
            .expect("failure")
        {
            AppEvent::ScanFailed(message) => assert_eq!(message, "disk gone"),
            other => panic!("unexpected second event: {other:?}"),
        }
    }

    #[test]
    fn a_full_queue_rejects_instead_of_blocking_or_growing() {
        let handler = EventHandler::channel_only(2);
        let sender = handler.sender();
        sender
            .try_send(AppEvent::ScanProgress { done: 1, total: 2 })
            .expect("the first event fits");
        sender
            .try_send(AppEvent::Tick)
            .expect("the second event fits");
        assert!(
            matches!(sender.try_send(AppEvent::Tick), Err(TrySendError::Full(_))),
            "a full queue must reject, not block"
        );
    }

    #[test]
    fn dropping_the_pump_disconnects_the_channel_and_joins_the_thread() {
        let handler = EventHandler::channel_only(4);
        let sender = handler.sender();
        drop(handler);
        assert!(
            sender.send(AppEvent::Tick).is_err(),
            "the receiver must be gone after the handler is dropped"
        );
    }

    #[test]
    fn start_and_drop_shut_the_pump_thread_down_promptly() {
        let started = std::time::Instant::now();
        let handler = EventHandler::start(Duration::from_millis(5));
        drop(handler);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "drop must join the pump thread within its poll timeout"
        );
    }

    #[test]
    fn stop_flag_is_the_thread_exit_condition() {
        let stop = Arc::new(AtomicBool::new(true));
        let active = AtomicBool::new(true);
        let (tx, _rx) = mpsc::sync_channel::<AppEvent>(QUEUE_CAPACITY);
        // A pre-stopped pump returns immediately; this must not hang the test.
        input_loop(Duration::from_millis(5), &stop, &active, &tx);
        assert!(stop.load(Ordering::SeqCst));
    }

    #[test]
    fn idle_scheduling_waits_a_second_and_active_effect_ticks_at_33_ms() {
        assert_eq!(IDLE_TIMEOUT, Duration::from_secs(1));
        assert_eq!(TICK_INTERVAL, Duration::from_millis(33));
        assert_eq!(poll_timeout(false), IDLE_TIMEOUT);
        assert_eq!(poll_timeout(true), TICK_INTERVAL);
    }
}
