//! Terminal-lifecycle tests on a real pseudo-terminal (Unix only).
//!
//! These run the shipped binary under `script(1)`, which allocates a pty (so
//! the TTY gate passes), feed it real keystrokes, and inspect the raw
//! transcript. They prove the dashboard leaves the alternate screen on a
//! normal quit and on an external SIGTERM, not just in unit-test fakes.
//!
//! When `script` is unavailable the tests return without failing and say so
//! on stderr, matching the reference PTY harness.

#![cfg(unix)]

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// crossterm's leave-alternate-screen sequence.
const LEAVE_ALT_SCREEN: &[u8] = b"\x1b[?1049l";

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_orion")
}

fn shell_quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

fn script_available() -> bool {
    match Command::new("script").arg("--version").output() {
        Ok(output) if output.status.success() => true,
        _ => {
            let _ = writeln!(
                std::io::stderr(),
                "skipping PTY test: script is not available"
            );
            false
        }
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// A running `script(1)` session with its pty stdin/stdout bridged to pipes.
struct Pty {
    child: Child,
    reader: Option<JoinHandle<Vec<u8>>>,
    chunks: Receiver<()>,
    buffer: Arc<Mutex<Vec<u8>>>,
}

impl Pty {
    fn spawn(command: &str) -> Self {
        let mut child = Command::new("script")
            .arg("-qec")
            .arg(command)
            .arg("/dev/null")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("script must spawn");

        let mut stdout = child.stdout.take().expect("piped script stdout");
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let reader_buffer = Arc::clone(&buffer);
        let (tx, chunks) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            loop {
                match stdout.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if let Ok(mut transcript) = reader_buffer.lock() {
                            transcript.extend_from_slice(&chunk[..read]);
                        }
                        let _ = tx.send(());
                    }
                }
            }
            match reader_buffer.lock() {
                Ok(transcript) => transcript.clone(),
                Err(poisoned) => poisoned.into_inner().clone(),
            }
        });

        Self {
            child,
            reader: Some(reader),
            chunks,
            buffer,
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        let stdin = self.child.stdin.as_mut().expect("piped script stdin");
        stdin.write_all(bytes).expect("write to the pty");
        stdin.flush().expect("flush the pty");
    }

    /// Wait until the transcript contains `needle`, or the timeout expires.
    fn wait_for(&self, needle: &[u8], timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if contains(&self.transcript(), needle) {
                return true;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let _ = self
                .chunks
                .recv_timeout(remaining.min(Duration::from_millis(50)));
        }
    }

    fn transcript(&self) -> Vec<u8> {
        match self.buffer.lock() {
            Ok(transcript) => transcript.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn finish(mut self) -> (std::process::ExitStatus, Vec<u8>) {
        // EOF lets a wedged shell finish; the TUI itself must already have
        // exited after `q`.
        drop(self.child.stdin.take());
        let status = self.child.wait().expect("wait for script");
        let transcript = self
            .reader
            .take()
            .expect("reader thread")
            .join()
            .expect("reader thread must not panic");
        (status, transcript)
    }
}

#[test]
fn tui_pty_quit_restores_the_alternate_screen() {
    if !script_available() {
        return;
    }

    let command = format!(
        "stty cols 120 rows 40; exec {} tui --demo --no-motion",
        shell_quote(bin())
    );
    let mut pty = Pty::spawn(&command);
    assert!(
        pty.wait_for(b"Findings", Duration::from_secs(30)),
        "the dashboard never drew its tabs"
    );

    pty.write(b"?");
    thread::sleep(Duration::from_millis(200));
    pty.write(b"\x1b");
    thread::sleep(Duration::from_millis(200));
    pty.write(b"q");
    thread::sleep(Duration::from_millis(200));

    let (status, transcript) = pty.finish();
    assert_eq!(status.code(), Some(0), "quit must exit cleanly");
    assert!(
        contains(&transcript, LEAVE_ALT_SCREEN),
        "the TUI did not leave the alternate screen on quit"
    );
}

#[test]
fn tui_pty_sigterm_restores_the_alternate_screen() {
    if !script_available() {
        return;
    }

    let script = format!(
        "set +e\n\
         stty cols 120 rows 40\n\
         ( sleep 2; kill -TERM $$ ) &\n\
         exec {bin} tui --demo --no-motion\n",
        bin = shell_quote(bin()),
    );
    let output = Command::new("script")
        .arg("-qec")
        .arg(script)
        .arg("/dev/null")
        .output()
        .expect("the pty runs");

    assert!(
        contains(&output.stdout, LEAVE_ALT_SCREEN),
        "SIGTERM left the alternate screen active"
    );
}
