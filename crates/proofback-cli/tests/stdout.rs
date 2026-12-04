//! What the binary does when it cannot write its output. Needs no PDFium.

use std::process::{Command, Stdio};

fn proofback() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_proofback"));
    c.env("NO_COLOR", "1").stdin(Stdio::null());
    c
}

/// `proofback schema | head -1`: once the reader is gone, the command ends quietly
/// with exit code 0 instead of panicking (exit code 101).
#[test]
fn closed_pipe_ends_quietly() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let out = proofback()
        .arg("schema")
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(stderr.is_empty(), "stderr: {stderr}");
}

/// Any other write failure is an I/O error: one line on stderr, exit code 3.
#[cfg(target_os = "linux")]
#[test]
fn full_disk_is_an_io_error() {
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let out = proofback()
        .arg("schema")
        .stdout(full)
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "stderr: {stderr}");
    assert!(
        stderr.starts_with("proofback: cannot write to standard output"),
        "stderr: {stderr}"
    );
}
