//! Ctrl-C handling for a real `orion scan` process.
//!
//! The tree is generated at test time so the scan is long enough to interrupt.
//! The child writes progress to a file (not a pipe), which lets the test wait
//! until the scan has actually started before sending SIGINT, and then read the
//! full diagnostic output without any pipe-buffer deadlock.
//!
//! Unix only: the test sends a real signal and `cfg` keeps it out of the
//! Windows build instead of marking a failing test as ignored.

#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};

/// Number of files in the generated tree. Together with [`LINES_PER_FILE`]
/// this makes the scan last comfortably longer than the 200 ms interrupt
/// delay, even on a fast machine.
const FILES: usize = 2000;

/// Crypto-matching lines per generated file.
const LINES_PER_FILE: usize = 100;

fn orion_binary() -> std::path::PathBuf {
    assert_cmd::cargo::cargo_bin!("orion").to_path_buf()
}

/// Create enough source files that the scan cannot finish before the signal.
fn generate_large_tree(root: &Path) {
    let mut payload = String::from("from Crypto.PublicKey import RSA\n");
    payload.push_str(&"RSA.generate(1024)\n".repeat(LINES_PER_FILE));

    for index in 0..FILES {
        let directory = root.join(format!("d{:02}", index / 100));
        fs::create_dir_all(&directory).expect("create tree directory");
        fs::write(directory.join(format!("f{index:05}.py")), &payload).expect("write tree file");
    }
}

/// Wait for the child, killing it and failing the test after `timeout`.
fn wait_with_timeout(child: &mut Child, timeout: Duration) -> ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().expect("poll orion") {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("orion did not exit within {timeout:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn interrupt_cli_exits_130_without_a_panic_or_backtrace() {
    let directory = tempfile::tempdir().expect("temp dir");
    generate_large_tree(directory.path());

    let stderr_path = directory.path().join("stderr.log");
    let stderr_file = fs::File::create(&stderr_path).expect("create stderr log");

    let mut child = Command::new(orion_binary())
        .arg("scan")
        .arg(directory.path())
        .args(["-f", "summary"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn orion scan");

    // Wait until the binary has installed its Ctrl-C handler and entered the
    // scan. The non-TTY progress reporter writes this line before reading any
    // file, so the subsequent signal is handled by Orion rather than by the
    // operating system's default action.
    let start_deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let started = fs::read(&stderr_path)
            .is_ok_and(|bytes| bytes.windows(b"scanning".len()).any(|w| w == b"scanning"));
        if started {
            break;
        }
        if let Some(status) = child.try_wait().expect("poll orion") {
            panic!("orion exited before the scan started: {status}");
        }
        if Instant::now() >= start_deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("orion never reported the start of the scan");
        }
        thread::sleep(Duration::from_millis(10));
    }

    thread::sleep(Duration::from_millis(200));
    if let Some(status) = child.try_wait().expect("poll orion") {
        panic!("orion finished before the 200 ms signal: {status}");
    }
    kill_process(Pid::from_child(&child), Signal::INT).expect("send SIGINT");

    let status = wait_with_timeout(&mut child, Duration::from_secs(30));
    assert_eq!(
        status.code(),
        Some(130),
        "an interrupted scan must exit 130, got {status}"
    );

    let stderr = String::from_utf8_lossy(&fs::read(&stderr_path).expect("read stderr log"))
        .to_ascii_lowercase();
    for forbidden in ["panic", "backtrace", "stack backtrace", "thread '"] {
        assert!(
            !stderr.contains(forbidden),
            "interrupted scan wrote {forbidden:?} to stderr:\n{stderr}"
        );
    }
}
