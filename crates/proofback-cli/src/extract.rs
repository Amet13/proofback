//! PDF parsing in an isolated child process (threat model in `SECURITY.md`).
//!
//! The parent runs `proofback __extract <pdf>`; the child lowers its own resource
//! limits, parses the PDF and prints [`proofback_pdf::Extracted`] as JSON. The parent
//! enforces a wall-clock timeout and kills the child if it is exceeded.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use proofback_pdf::{Extracted, Limits};
use proofback_store::{Error, LimitsConfig, Result};

/// Memory ceiling for the child process (address space), in bytes.
const CHILD_MEMORY: u64 = 4 << 30;

/// Parse a PDF in a child process.
pub fn extract_isolated(pdf: &Path, limits: &LimitsConfig) -> Result<Extracted> {
    run_child(pdf, limits, None)
}

/// For the locator: page boxes and the text of `pages`, read in a child process.
/// Without PDFium the text is left out.
pub fn extract_pages_isolated(
    pdf: &Path,
    limits: &LimitsConfig,
    pages: &[u32],
) -> Result<Extracted> {
    let list = pages
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    run_child(pdf, limits, Some(format!("pages={list}")))
}

fn run_child(pdf: &Path, limits: &LimitsConfig, mode: Option<String>) -> Result<Extracted> {
    let exe = std::env::current_exe()
        .map_err(|e| Error::Input(format!("cannot locate the proofback executable: {e}")))?;
    let mut child = Command::new(exe)
        .arg("__extract")
        .arg(pdf)
        .arg(limits.max_pdf_mb.to_string())
        .arg(limits.max_pages.to_string())
        .arg(limits.max_annotations.to_string())
        .arg(limits.parse_timeout_secs.to_string())
        .args(mode)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Input(format!("cannot start the PDF parser: {e}")))?;
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let out_thread = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stdout.read_to_end(&mut b);
        b
    });
    let err_thread = std::thread::spawn(move || {
        let mut b = String::new();
        let _ = stderr.read_to_string(&mut b);
        b
    });
    let deadline = Instant::now() + Duration::from_secs(limits.parse_timeout_secs.max(1));
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Input(format!(
                    "parsing {} took longer than {} s and was stopped",
                    pdf.display(),
                    limits.parse_timeout_secs
                )));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(Error::Input(format!("PDF parser failed: {e}"))),
        }
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    if !status.success() {
        let msg = err.trim();
        return Err(Error::Input(if msg.is_empty() {
            format!(
                "the PDF parser stopped unexpectedly ({status}); the file may be damaged or too large"
            )
        } else {
            msg.to_owned()
        }));
    }
    serde_json::from_slice(&out)
        .map_err(|e| Error::Input(format!("PDF parser returned invalid data: {e}")))
}

/// Entry point of the child process. Returns the process exit code.
pub fn child_main(args: &[String]) -> i32 {
    let (pdf, max_mb, max_pages, max_annots, timeout, pages) = match args {
        [a, b, c, d, e] => (a, b, c, d, e, None),
        [a, b, c, d, e, m] if m.starts_with("pages=") => {
            let list: Vec<u32> = m["pages=".len()..]
                .split(',')
                .filter_map(|p| p.parse().ok())
                .collect();
            (a, b, c, d, e, Some(list))
        }
        _ => {
            eprintln!("internal: bad __extract arguments");
            return 2;
        }
    };
    let num = |s: &String| s.parse::<u64>().unwrap_or(0);
    lower_limits(num(timeout));
    let limits = Limits {
        max_bytes: num(max_mb).saturating_mul(1024 * 1024),
        max_pages: num(max_pages) as usize,
        max_annotations: num(max_annots) as usize,
    };
    let bytes = match std::fs::metadata(pdf) {
        Ok(m) if m.len() > limits.max_bytes => {
            eprintln!("{pdf} is larger than the {} MB limit", num(max_mb));
            return 3;
        }
        Ok(_) => match std::fs::read(pdf) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("cannot read {pdf}: {e}");
                return 3;
            }
        },
        Err(e) => {
            eprintln!("cannot read {pdf}: {e}");
            return 3;
        }
    };
    let pdfium = match (proofback_pdf::load_pdfium(None), &pages) {
        (Ok(p), _) => Some(p),
        // The locator works without PDFium when every query has text.
        (Err(_), Some(_)) => None,
        (Err(e), None) => {
            eprintln!("{e}");
            return 3;
        }
    };
    let result = match (&pages, &pdfium) {
        (Some(list), p) => proofback_pdf::extract_pages(p.as_ref(), &bytes, limits, list),
        (None, Some(p)) => proofback_pdf::extract(p, &bytes, limits),
        (None, None) => unreachable!("checked above"),
    };
    match result {
        Ok(x) => {
            let json = serde_json::to_string(&x).expect("serialisable");
            println!("{json}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

#[cfg(unix)]
fn lower_limits(cpu_secs: u64) {
    use rlimit::Resource;
    // Best effort: some platforms do not enforce every limit.
    let _ = Resource::AS.set(CHILD_MEMORY, CHILD_MEMORY);
    let cpu = cpu_secs.max(1);
    let _ = Resource::CPU.set(cpu, cpu);
    let _ = Resource::CORE.set(0, 0);
}

#[cfg(not(unix))]
fn lower_limits(_cpu_secs: u64) {
    let _ = CHILD_MEMORY;
}
