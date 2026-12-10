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

#[test]
fn init_warns_when_main_file_is_missing_and_read_errors_are_plain() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_proofback"))
            .args(args)
            .current_dir(dir.path())
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let (code, out, _) = run(&["init"]);
    assert_eq!(code, 0);
    assert!(out.contains("main.tex does not exist here"), "{out}");
    let (code, _, err) = run(&["import", "missing.pdf"]);
    assert_eq!(code, 3);
    assert!(err.contains("no such file; check the path"), "{err}");
    assert!(!err.contains("os error"), "{err}");
    let (code, _, err) = run(&["import", "."]);
    assert_eq!(code, 3);
    assert!(err.contains("it is a folder, not a file"), "{err}");
}
