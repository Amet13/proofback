//! `proofback locate` through the real binary: single queries, JSON Lines on stdin,
//! exit codes, and no `.proofback/` read or written.
//! Needs PDFium; skipped when it is missing unless `PROOFBACK_REQUIRE_PDFIUM=1`.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn run(dir: &Path, args: &[&str], stdin: Option<&str>) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_proofback"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(s) = stdin {
        child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.path().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn locate_maps_pdf_positions_to_source() {
    let pdfium = match proofback_pdf::load_pdfium(None) {
        Ok(p) => p,
        Err(e) if std::env::var_os("PROOFBACK_REQUIRE_PDFIUM").is_none() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/thesis-long"),
        d,
    );
    // A unique word run on page 3 and its rectangle, read from the PDF.
    let pdf = std::fs::read(d.join("main.pdf")).unwrap();
    let page = proofback_pdf::TextExtractor::open(&pdfium, &pdf)
        .unwrap()
        .page(3)
        .unwrap();
    let words: Vec<(String, [f32; 4])> = {
        let mut v = Vec::new();
        let mut cur = String::new();
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for c in &page.chars {
            if c.c.is_alphabetic() {
                cur.push(c.c);
                b = [
                    b[0].min(c.bbox[0]),
                    b[1].min(c.bbox[1]),
                    b[2].max(c.bbox[2]),
                    b[3].max(c.bbox[3]),
                ];
            } else if !cur.is_empty() {
                v.push((std::mem::take(&mut cur), b));
                b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            }
        }
        v
    };
    let (text, rect) = words
        .windows(4)
        .filter(|w| {
            w.iter()
                .all(|x| (x.1[1] - w[0].1[1]).abs() < 2.0 && x.0.len() > 3)
        })
        .map(|w| {
            let t = w.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" ");
            let r = [w[0].1[0], w[0].1[1], w[3].1[2], w[0].1[3]];
            (t, r)
        })
        .find(|(t, _)| page.text().matches(t.as_str()).count() == 1)
        .expect("a unique run of four words");
    let rect_arg = format!("{},{},{},{}", rect[0], rect[1], rect[2], rect[3]);

    let (code, out, err) = run(
        d,
        &[
            "locate",
            "--pdf",
            "main.pdf",
            "--synctex",
            "main.synctex.gz",
            "--page",
            "3",
            "--rect",
            &rect_arg,
            "--text",
            &text,
            "--json",
        ],
        None,
    );
    assert_eq!(code, 0, "{err}");
    let r: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(r["confidence"], "exact", "{r}");
    let file = r["file"].as_str().unwrap();
    let src = std::fs::read_to_string(d.join(file)).unwrap();
    let line = src
        .lines()
        .nth(r["line"].as_u64().unwrap() as usize - 1)
        .unwrap();
    assert!(
        line.contains(text.split(' ').next().unwrap()),
        "{line} / {text}"
    );

    // Rectangle only (text from the PDF), and human output.
    let (code, out, _) = run(
        d,
        &[
            "locate",
            "--pdf",
            "main.pdf",
            "--synctex",
            "main.synctex.gz",
            "--page",
            "3",
            "--rect",
            &rect_arg,
        ],
        None,
    );
    assert_eq!(code, 0);
    assert!(out.starts_with(file) && out.contains("exact"), "{out}");

    // Many queries on stdin; text-only mode without --synctex.
    let lines = format!(
        "{{\"page\": 3, \"rect\": [{}, {}, {}, {}], \"text\": {}}}\n\n{{\"page\": 3, \"text\": \"zz qq not in the thesis\"}}\n{{\"page\": 999, \"text\": \"x\"}}\n",
        rect[0],
        rect[1],
        rect[2],
        rect[3],
        serde_json::to_string(&text).unwrap()
    );
    let (code, out, err) = run(d, &["locate", "--pdf", "main.pdf", "--stdin"], Some(&lines));
    assert_eq!(code, 0, "{err}");
    let rs: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rs.len(), 3);
    assert_eq!(rs[0]["file"], file);
    assert_eq!(rs[1]["confidence"], "page");
    assert!(
        rs[1].get("file").is_none() && rs[1].get("line").is_none(),
        "{}",
        rs[1]
    );
    assert!(rs[2]["reason"].as_str().unwrap().contains("not in the PDF"));

    // Exit codes: usage 2, unreadable input 3.
    assert_eq!(
        run(d, &["locate", "--pdf", "main.pdf", "--page", "3"], None).0,
        2
    );
    assert_eq!(
        run(
            d,
            &[
                "locate", "--pdf", "main.pdf", "--page", "3", "--rect", "1,2,3"
            ],
            None
        )
        .0,
        2
    );
    assert_eq!(
        run(
            d,
            &["locate", "--pdf", "main.pdf", "--stdin", "--page", "3"],
            Some("")
        )
        .0,
        2
    );
    assert_eq!(
        run(
            d,
            &[
                "locate",
                "--pdf",
                "missing.pdf",
                "--page",
                "3",
                "--text",
                "abc"
            ],
            None
        )
        .0,
        3
    );
    assert_eq!(
        run(
            d,
            &[
                "locate", "--pdf", "main.tex", "--page", "3", "--text", "abc"
            ],
            None
        )
        .0,
        3
    );
    let (code, _, err) = run(
        d,
        &["locate", "--pdf", "main.pdf", "--stdin"],
        Some("{\"page\": 3}\n"),
    );
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("line 1"), "{err}");

    // Stateless: nothing under .proofback/ was created.
    assert!(!d.join(".proofback").exists());
}
