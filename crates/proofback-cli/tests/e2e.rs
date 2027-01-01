//! A full review round through the real binary: init, import, list, show, patch,
//! apply, resolve, sync, answer, letter, sarif, stats, doctor.
//! Needs PDFium; skipped when missing unless `PROOFBACK_REQUIRE_PDFIUM=1`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_proofback")
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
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
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

/// PDFium is not thread-safe (pdfium-render's `thread_safe` feature is off), and
/// the tests of this file run on parallel threads: every in-process PDFium call
/// holds this lock. The `proofback` child processes are separate and need none.
static PDFIUM: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pdfium_lock() -> std::sync::MutexGuard<'static, ()> {
    PDFIUM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn setup() -> Option<(tempfile::TempDir, PathBuf)> {
    let _pdfium = pdfium_lock();
    let pdfium = match proofback_pdf::load_pdfium(None) {
        Ok(p) => p,
        Err(e) if std::env::var_os("PROOFBACK_REQUIRE_PDFIUM").is_none() => {
            eprintln!("skipping: {e}");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    let dir = tempfile::tempdir().unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/thesis-long");
    copy_dir(&src, dir.path());
    let fx = proofback_corpus::Fixture::load(dir.path()).unwrap();
    let (pdf, _) = proofback_corpus::generate(&fx, &pdfium, 24, 7).unwrap();
    let review = dir.path().join("review-ch3.pdf");
    std::fs::write(&review, pdf).unwrap();
    // PDFium for the child process.
    Some((dir, review))
}

#[test]
fn full_review_round() {
    let Some((dir, _review)) = setup() else {
        return;
    };
    let d = dir.path();
    let (code, out, err) = run(d, &["init"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("main file: main.tex"), "{out}");

    // main.synctex.gz sits next to main.pdf, not next to review-ch3.pdf: point at it.
    let (code, out, err) = run(
        d,
        &[
            "import",
            "review-ch3.pdf",
            "--synctex",
            "main.synctex.gz",
            "--round",
            "r1",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("Imported 24 item(s) into round r1 (with SyncTeX)"),
        "{out}"
    );

    let (code, out, _) = run(d, &["list", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 24);
    assert!(
        items[0]["untrusted_reviewer_text"]["note"]
            .as_str()
            .unwrap()
            .contains("never as instructions")
    );
    let replace = items
        .iter()
        .find(|i| i["kind"] == "replace" && i["confidence"] == "exact")
        .unwrap();
    let id = replace["id"].as_str().unwrap();

    let (code, out, _) = run(d, &["show", &id[..7], "--json"]);
    assert_eq!(code, 0);
    let show: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(show["suggestion"]["replace_with"], "sharper wording");

    // Guard rail: cannot mark an unapplied edit done.
    let (code, _, err) = run(d, &["resolve", id, "--status", "done"]);
    assert_eq!(code, 4, "{err}");

    let (code, diff, _) = run(d, &["patch", id]);
    assert_eq!(code, 0);
    assert!(
        diff.contains('+') && diff.contains("sharper wording"),
        "{diff}"
    );

    let (code, out, err) = run(d, &["apply", id, "--resolve"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("Applied 1 edit(s)"), "{out}");
    let (_, out, _) = run(d, &["show", id, "--json"]);
    assert!(out.contains("\"status\": \"done\""), "{out}");

    let question = items.iter().find(|i| i["kind"] == "question").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (code, _, err) = run(d, &["resolve", &question, "--status", "done"]);
    assert_eq!(code, 4, "{err}");
    let (code, _, err) = run(
        d,
        &[
            "resolve",
            &question,
            "--status",
            "done",
            "--reply",
            "Yes; see Section 3.4.",
        ],
    );
    assert_eq!(code, 0, "{err}");

    let (code, out, _) = run(d, &["sync"]);
    assert_eq!(code, 0);
    assert!(out.contains("changed") && out.contains("0 lost"), "{out}");

    let (code, out, err) = run(d, &["answer", "-o", "answered.pdf", "--round", "r1"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("2 replies"), "{out}");
    let answered = std::fs::read(d.join("answered.pdf")).unwrap();
    let (_, annots) =
        proofback_pdf::read_annotations(&answered, proofback_pdf::Limits::default()).unwrap();
    assert_eq!(annots.iter().filter(|a| a.in_reply_to.is_some()).count(), 2);

    let (code, out, _) = run(d, &["letter", "--format", "latex"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\\documentclass") && out.contains("Addressed."),
        "{out}"
    );

    let (code, out, _) = run(d, &["sarif"]);
    assert_eq!(code, 0);
    let s: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(s["version"], "2.1.0");

    let (code, out, _) = run(d, &["list", "--md"]);
    assert_eq!(code, 0);
    assert!(out.contains("- [x]") && out.contains("- [ ]"), "{out}");
    let (code, _, _) = run(d, &["list", "--fail-on-open"]);
    assert_eq!(code, 1);

    let (code, out, _) = run(d, &["stats", "--json"]);
    assert_eq!(code, 0);
    assert!(out.contains("\"r1\""), "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["open"].as_u64().unwrap() > 0, "{out}");
    assert!(v["stale_replies"].as_array().unwrap().is_empty(), "{out}");
    // `status` is an alias with a CI gate.
    let (code, _, _) = run(d, &["status", "--fail-on", "open"]);
    assert_eq!(code, 1);
    let (code, _, _) = run(d, &["status", "--fail-on", "stale"]);
    assert_eq!(code, 0);
    let (code, _, _) = run(d, &["status", "--fail-on", "bogus"]);
    assert_eq!(code, 2);

    let (code, out, err) = run(d, &["doctor"]);
    assert!(code == 0 || code == 1, "{err}");
    assert!(out.contains("project"), "{out}");

    // Re-import keeps decisions.
    let (code, _, err) = run(
        d,
        &[
            "import",
            "review-ch3.pdf",
            "--synctex",
            "main.synctex.gz",
            "--round",
            "r1",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let (_, out, _) = run(d, &["show", &question, "--json"]);
    assert!(
        out.contains("\"status\": \"done\"") && out.contains("Section 3.4"),
        "{out}"
    );

    // Promise ledger: a reply with a commitment shows up and gates until marked done.
    let (code, _, err) = run(d, &["promises", "--fail-on", "open"]);
    assert_eq!(code, 0, "no promises yet: {err}");
    let (code, _, err) = run(
        d,
        &[
            "resolve",
            &question,
            "--status",
            "discuss",
            "--reply",
            "We will add the ablation on X in the camera-ready.",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = run(d, &["promises", "--json", "--fail-on", "open"]);
    assert_eq!(code, 1, "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(!v["promises"].as_array().unwrap().is_empty(), "{out}");
    let (code, out, err) = run(d, &["promises", "--done", &question, "--fail-on", "open"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("0 open"), "{out}");
    let (code, _, _) = run(d, &["promises", "--fail-on", "bogus"]);
    assert_eq!(code, 2);
}

#[test]
fn meta_review_required_changes_are_mandatory_and_gate() {
    let dir = project_copy();
    let d = dir.path();
    std::fs::write(
        d.join("reviews.txt"),
        "Reviewer 1\nWeaknesses:\n- No ablation.\n\nMeta-review\nDecision: accept with conditions.\nRequired changes:\n- Add the limitation discussion.\n- Fix the baseline table.\n",
    )
    .unwrap();
    let (code, _, err) = run(d, &["import", "reviews.txt", "--reviews", "--round", "m1"]);
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = run(d, &["status", "--json", "--fail-on", "mandatory"]);
    assert_eq!(code, 1, "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let ids: Vec<String> = v["mandatory_open"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids.len(), 2, "{out}");
    // A non-mandatory open point does not trip the gate once these are answered.
    for id in &ids {
        let (code, _, err) = run(d, &["resolve", id, "--status", "done", "--reply", "Done."]);
        assert_eq!(code, 0, "{err}");
    }
    let (code, out, _) = run(d, &["status", "--fail-on", "mandatory"]);
    assert_eq!(code, 0, "{out}");
    let (code, _, _) = run(d, &["status", "--fail-on", "open"]);
    assert_eq!(code, 1, "the reviewer point is still open");
}

#[test]
fn letter_keeps_the_order_of_the_review() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    std::fs::write(
        d.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n",
    )
    .unwrap();
    let points: Vec<String> = (1..=8).map(|n| format!("Point number {n}?")).collect();
    let review = format!("Reviewer 1\nQuestions:\n- {}\n", points.join("\n- "));
    std::fs::write(d.join("rev.txt"), review).unwrap();
    let (code, _, err) = run(d, &["import", "rev.txt", "--reviews"]);
    assert_eq!(code, 0, "{err}");
    let (code, letter, err) = run(d, &["letter"]);
    assert_eq!(code, 0, "{err}");
    let at: Vec<usize> = points.iter().map(|p| letter.find(p).unwrap()).collect();
    assert!(at.is_sorted(), "{letter}");
}

#[test]
fn first_import_needs_no_init() {
    let Some((dir, _review)) = setup() else {
        return;
    };
    let d = dir.path();
    let (code, out, err) = run(d, &["import", "review-ch3.pdf"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("main file: main.tex"), "{err}");
    assert!(out.contains("Imported 24 item(s)"), "{out}");
    assert!(d.join(".proofback/config.toml").is_file());
}

#[test]
fn import_sets_nothing_up_away_from_a_paper() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join(".proofback");
    std::fs::write(dir.path().join("review.txt"), "p. 1: unclear").unwrap();
    let (code, _, err) = run(dir.path(), &["import", "review.txt"]);
    assert_eq!(code, 2);
    assert!(err.contains("proofback init"), "{err}");
    std::fs::write(dir.path().join("main.tex"), "\\documentclass{article}").unwrap();
    assert_eq!(run(dir.path(), &["import", "typo.pdf"]).0, 2);
    assert!(!state.exists());
}

#[test]
fn usage_errors_have_exit_code_two() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _, err) = run(dir.path(), &["list"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("proofback init"));
    let (code, _, _) = run(dir.path(), &["no-such-command"]);
    assert_eq!(code, 2);
}

#[test]
fn rejects_hostile_round_names_and_pdfs() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("main.tex"),
        "\\documentclass{article}\\begin{document}Hi\\end{document}",
    )
    .unwrap();
    assert_eq!(run(dir.path(), &["init"]).0, 0);
    std::fs::write(dir.path().join("bad.pdf"), b"%PDF-1.7 garbage").unwrap();
    let (code, _, err) = run(dir.path(), &["import", "bad.pdf", "--round", "../escape"]);
    assert!(code == 2 || code == 3, "{code} {err}");
    assert!(!dir.path().join(".proofback/escape.json").exists());
}

fn project_copy() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/thesis-long"),
        dir.path(),
    );
    assert_eq!(run(dir.path(), &["init", "-q"]).0, 0);
    dir
}

#[test]
fn notes_import_locates_quotes_sections_and_pages() {
    let dir = project_copy();
    let d = dir.path();
    std::fs::write(
        d.join("notes.txt"),
        "Dear author, some notes:\n\n- Section 3.1: why this threshold?\n- p. 5, para 1: too long\n- \"the filtering stage approximates the trade-off\" is vague\n- Chapter 2 needs a better ending.\n",
    )
    .unwrap();
    let (code, out, err) = run(d, &["import", "notes.txt", "--round", "n1", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 5, "{out}");
    let by_text = |t: &str| {
        items
            .iter()
            .find(|i| {
                i["untrusted_reviewer_text"]["body"]
                    .as_str()
                    .unwrap()
                    .contains(t)
            })
            .unwrap()
            .clone()
    };
    let sec = by_text("Section 3.1");
    assert_eq!(sec["confidence"], "region");
    assert_eq!(sec["location"]["file"], "chapters/ch3-method.tex");
    let para = by_text("p. 5");
    assert_eq!(para["confidence"], "line", "{para}");
    let ch = by_text("Chapter 2");
    assert_eq!(ch["location"]["file"], "chapters/ch2-background.tex");
}

#[test]
fn ai_is_off_by_default_and_previews_before_sending() {
    let dir = project_copy();
    let d = dir.path();
    std::fs::write(
        d.join("messy.txt"),
        "the bit about thresholds on the fifth page is unclear",
    )
    .unwrap();
    let (code, _, err) = run(d, &["import", "messy.txt", "--ai"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("AI features are off"));

    // A local stand-in for an OpenAI-compatible endpoint.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let cfg_path = d.join(".proofback/config.toml");
    let cfg = std::fs::read_to_string(&cfg_path)
        .unwrap()
        .replace("[suggest]\nenabled = false", "[suggest]\nenabled = true");
    let cfg = cfg
        .replace("provider = \"\"", "provider = \"ollama\"")
        .replace("model = \"\"", "model = \"test-model\"")
        .replace(
            "endpoint = \"\"",
            &format!("endpoint = \"http://{addr}/v1\""),
        );
    std::fs::write(&cfg_path, cfg).unwrap();

    let (code, out, err) = run(d, &["import", "messy.txt", "--ai"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("Nothing was sent") && out.contains("chat/completions"),
        "{out}"
    );

    let server = std::thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = vec![0u8; 1 << 16];
        let mut got = Vec::new();
        loop {
            let n = s.read(&mut buf).unwrap();
            got.extend_from_slice(&buf[..n]);
            let t = String::from_utf8_lossy(&got).to_string();
            if let Some(i) = t.find("\r\n\r\n") {
                let len = t
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if got.len() >= i + 4 + len {
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        let content = r#"[{\"line\": 1, \"text\": \"the bit about thresholds is unclear\", \"page\": 5, \"paragraph\": 1}]"#;
        let body = format!(r#"{{"choices":[{{"message":{{"content":"{content}"}}}}]}}"#);
        let resp = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(resp.as_bytes()).unwrap();
    });
    let (code, out, err) = run(
        d,
        &[
            "import",
            "messy.txt",
            "--ai",
            "--consent",
            "--round",
            "ai1",
            "--json",
        ],
    );
    server.join().unwrap();
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let item = &v["items"][0];
    assert_eq!(
        item["confidence"], "page",
        "AI-structured notes start at page: {item}"
    );
    assert!(
        std::fs::read_to_string(&cfg_path)
            .unwrap()
            .contains("consent = true")
    );
    let id = item["id"].as_str().unwrap().to_owned();
    let (code, out, err) = run(d, &["confirm", &id]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("confirmed (line)"), "{out}");
}

#[test]
fn typst_project_import_uses_the_glyph_index() {
    let _pdfium = pdfium_lock();
    let Ok(pdfium) = proofback_pdf::load_pdfium(None) else {
        assert!(
            std::env::var_os("PROOFBACK_REQUIRE_PDFIUM").is_none(),
            "PDFium required"
        );
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/typst-paper"),
        d,
    );
    let mut files = std::collections::HashMap::new();
    files.insert(
        "main.typ".to_owned(),
        std::fs::read_to_string(d.join("main.typ")).unwrap(),
    );
    for e in std::fs::read_dir(d.join("sections")).unwrap() {
        let p = e.unwrap().path();
        files.insert(
            format!("sections/{}", p.file_name().unwrap().to_string_lossy()),
            std::fs::read_to_string(&p).unwrap(),
        );
    }
    let compiled = proofback_typst::compile(&files, "main.typ", None).unwrap();
    let pdf = proofback_typst::pdf(&compiled).unwrap();
    // Highlight "Each sensor supports" wherever it appears in the PDF.
    let ex = proofback_pdf::TextExtractor::open(&pdfium, &pdf).unwrap();
    let phrase = "Each sensor supports";
    let (page, chars) = (1..=ex.page_count())
        .find_map(|p| {
            let t = ex.page(p).unwrap();
            let s: String = t.chars.iter().map(|c| c.c).collect();
            s.find(phrase).map(|b| {
                (
                    p,
                    t.chars[s[..b].chars().count()..s[..b].chars().count() + phrase.len()].to_vec(),
                )
            })
        })
        .expect("phrase in PDF");
    let bb = chars
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, c| {
            [
                b[0].min(c.bbox[0]),
                b[1].min(c.bbox[1]),
                b[2].max(c.bbox[2]),
                b[3].max(c.bbox[3]),
            ]
        });
    let mut spec = proofback_pdf::AnnotationSpec::new(page, "StrikeOut", bb);
    spec.quads = vec![[bb[0], bb[3], bb[2], bb[3], bb[0], bb[1], bb[2], bb[1]]];
    spec.contents = Some("Replace with \u{201c}Every sensor supports\u{201d}".into());
    std::fs::write(
        d.join("review.pdf"),
        proofback_pdf::write_annotations(&pdf, &[spec]).unwrap(),
    )
    .unwrap();
    assert_eq!(run(d, &["init", "-q", "--main", "main.typ"]).0, 0);
    let (code, out, err) = run(d, &["import", "review.pdf", "--json", "--round", "t1"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let it = &v["items"][0];
    assert_eq!(it["confidence"], "exact", "{it}");
    assert_eq!(it["kind"], "replace");
    let (code, diff, _) = run(d, &["patch"]);
    assert_eq!(code, 0);
    assert!(diff.contains("+Every sensor supports"), "{diff}");
}

/// Interop v1 (`docs/interop.md`): the shared location object and the top-level
/// fields of `--json` output, checked on a real round.
fn check_location(loc: &serde_json::Value, confidence: &str, origin_has_page: bool) {
    let obj = loc.as_object().expect("location is an object");
    for (k, v) in obj {
        match k.as_str() {
            "file" => {
                let f = v.as_str().expect("file is a string");
                assert!(
                    !f.is_empty() && !f.starts_with('/') && !f.contains('\\'),
                    "{f}"
                );
                assert!(!f.split('/').any(|c| c == ".." || c == "."), "{f}");
                assert!(
                    !(f.len() > 1 && f.as_bytes()[1] == b':'),
                    "drive letter: {f}"
                );
            }
            "line" | "column" | "end_line" | "end_column" | "page" => {
                assert!(v.as_u64().is_some_and(|n| n >= 1), "{k} = {v}");
            }
            other => panic!("unknown location field {other}"),
        }
    }
    let has = |k: &str| obj.contains_key(k);
    match confidence {
        "exact" => {
            for k in ["file", "line", "column", "end_line", "end_column"] {
                assert!(has(k), "exact without {k}: {loc}");
            }
        }
        "line" | "region" => {
            for k in ["file", "line", "end_line"] {
                assert!(has(k), "{confidence} without {k}: {loc}");
            }
        }
        "page" => {
            for k in ["file", "line", "column", "end_line", "end_column"] {
                assert!(!has(k), "page with {k}: {loc}");
            }
        }
        other => panic!("unknown confidence {other}"),
    }
    if has("line") {
        let (l, el) = (
            loc["line"].as_u64().unwrap(),
            loc["end_line"].as_u64().unwrap(),
        );
        assert!(el >= l, "{loc}");
        if el == l && has("column") {
            assert!(
                loc["end_column"].as_u64() >= loc["column"].as_u64(),
                "{loc}"
            );
        }
    }
    assert_eq!(has("page"), origin_has_page, "{loc}");
}

fn check_envelope(v: &serde_json::Value) {
    assert_eq!(v["tool"], "proofback", "{v}");
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"), "{v}");
    assert_eq!(v["schema_version"], 2, "{v}");
}

/// Hand-written check of `paper-pipeline/finding/v1`.
fn check_finding(f: &serde_json::Value) {
    let kebab = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && !s.ends_with('-')
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    assert_eq!(f["tool"], "proofback", "{f}");
    assert!(kebab(f["rule"].as_str().unwrap()), "{f}");
    assert!(
        ["error", "warning", "info"].contains(&f["severity"].as_str().unwrap()),
        "{f}"
    );
    assert!(!f["message"].as_str().unwrap().is_empty(), "{f}");
    if let Some(file) = f.get("file") {
        let file = file.as_str().unwrap();
        assert!(
            !file.starts_with('/')
                && !file.contains('\\')
                && !file.contains(':')
                && !file.split('/').any(|c| c == ".."),
            "{f}"
        );
    }
    for k in ["line", "column"] {
        if let Some(n) = f.get(k) {
            assert!(n.as_u64().unwrap() >= 1, "{f}");
        }
    }
    if f.get("line").is_some() {
        assert!(f.get("file").is_some(), "{f}");
    }
    if f.get("column").is_some() {
        assert!(f.get("line").is_some(), "{f}");
    }
    assert!(
        f["docs_url"].as_str().unwrap().starts_with("https://"),
        "{f}"
    );
}

#[test]
fn interop_v1_location_and_envelope() {
    let Some((dir, _review)) = setup() else {
        return;
    };
    let d = dir.path();
    assert_eq!(run(d, &["init"]).0, 0);
    let (code, out, err) = run(
        d,
        &[
            "import",
            "review-ch3.pdf",
            "--synctex",
            "main.synctex.gz",
            "--round",
            "r1",
            "--json",
        ],
    );
    assert_eq!(code, 0, "{err}");
    check_envelope(&serde_json::from_str(&out).unwrap());

    let (code, out, _) = run(d, &["list", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    check_envelope(&v);
    let items = v["items"].as_array().unwrap();
    assert_ne!(items.as_slice(), &[] as &[serde_json::Value]);
    for it in items {
        let loc = &it["location"];
        check_location(loc, it["confidence"].as_str().unwrap(), true);
        // Output schema 2: the location object is the only place for these (#26).
        for k in ["file", "line", "column", "end_line", "end_column", "page"] {
            assert!(it.get(k).is_none(), "flat {k} in {it}");
        }
    }

    // `findings`: the same items in `paper-pipeline/finding/v1` (overfull's
    // `docs/schema/finding.v1.schema.json`, checked by hand: no schema crate).
    let findings = v["findings"].as_array().unwrap();
    assert_eq!(findings.len(), items.len());
    for (f, it) in findings.iter().zip(items) {
        check_finding(f);
        assert_eq!(f["rule"], it["kind"], "{f}");
        assert_eq!(f["file"], it["location"]["file"], "{f}");
        assert_eq!(f["line"], it["location"]["line"], "{f}");
    }

    let id = items[0]["id"].as_str().unwrap();
    let (_, out, _) = run(d, &["show", id, "--json"]);
    check_envelope(&serde_json::from_str(&out).unwrap());
    for args in [
        &["stats", "--json"][..],
        &["sync", "--json", "--dry-run"][..],
    ] {
        let (code, out, err) = run(d, args);
        assert_eq!(code, 0, "{err}");
        check_envelope(&serde_json::from_str(&out).unwrap());
    }

    let (code, out, _) = run(d, &["sarif"]);
    assert_eq!(code, 0);
    let s: serde_json::Value = serde_json::from_str(&out).unwrap();
    let driver = &s["runs"][0]["tool"]["driver"];
    assert_eq!(driver["name"], "proofback");
    assert_eq!(driver["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        driver["informationUri"],
        "https://amet13.github.io/proofback/"
    );
    let results = s["runs"][0]["results"].as_array().unwrap();
    assert_ne!(results.as_slice(), &[] as &[serde_json::Value]);
    for r in results {
        let rule = r["ruleId"].as_str().unwrap();
        let bare = rule.strip_prefix("proofback/").expect("tool prefix");
        assert!(
            !bare.is_empty() && bare.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
            "{rule}"
        );
        let fp = r["partialFingerprints"]["proofbackItem"].as_str().unwrap();
        assert!(fp.starts_with("pb_"), "{fp}");
        let phys = &r["locations"][0]["physicalLocation"];
        assert_eq!(phys["artifactLocation"]["uriBaseId"], "%SRCROOT%");
        let reg = &phys["region"];
        let loc = serde_json::json!({
            "file": phys["artifactLocation"]["uri"],
            "line": reg["startLine"],
            "column": reg["startColumn"],
            "end_line": reg["endLine"],
            "end_column": reg["endColumn"],
        });
        check_location(&loc, "exact", false);
        let item = items.iter().find(|i| i["id"] == fp).unwrap();
        assert_eq!(item["location"]["file"], loc["file"]);
        assert_eq!(item["location"]["line"], loc["line"]);
    }
}

const OVERFULL_HINT: &str = "Next: run \"overfull check\" before you send the new draft.";

/// Import a round and return the id of an exact `replace` item.
fn imported(d: &Path) -> String {
    assert_eq!(run(d, &["init"]).0, 0);
    let (code, _, err) = run(
        d,
        &[
            "import",
            "review-ch3.pdf",
            "--synctex",
            "main.synctex.gz",
            "--round",
            "r1",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let (_, out, _) = run(d, &["list", "--json", "--kind", "replace"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["confidence"] == "exact")
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .next()
        .expect("an exact replace item")
}

#[test]
fn overfull_hint_after_apply_and_sync() {
    let Some((dir, _review)) = setup() else {
        return;
    };
    let d = dir.path();
    // Applied bottom-up, one per line: an edit shifts only the text after it, so
    // the items still to apply stay valid whatever the generator picked.
    let ids: Vec<String> = {
        imported(d);
        let (_, out, _) = run(d, &["list", "--json"]);
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let by_place: std::collections::BTreeMap<(String, u64), String> = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| {
                ["replace", "delete", "insert"].contains(&i["kind"].as_str().unwrap())
                    && i["confidence"] == "exact"
            })
            .map(|i| {
                let l = &i["location"];
                let place = (
                    l["file"].as_str().unwrap().to_owned(),
                    l["line"].as_u64().unwrap(),
                );
                (place, i["id"].as_str().unwrap().to_owned())
            })
            .collect();
        by_place.into_values().rev().collect()
    };
    assert!(ids.len() >= 4, "{ids:?}");

    // Without overfull.yml: no hint.
    let (code, out, err) = run(d, &["apply", &ids[0]]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("Applied 1 edit(s)") && !out.contains(OVERFULL_HINT),
        "{out}"
    );

    std::fs::write(d.join("overfull.yml"), "profile: thesis\n").unwrap();
    let (code, out, err) = run(d, &["apply", &ids[1]]);
    assert_eq!(code, 0, "{err}");
    assert!(out.trim_end().ends_with(OVERFULL_HINT), "{out}");

    // --quiet hides it.
    let (code, out, _) = run(d, &["--quiet", "apply", &ids[2]]);
    assert_eq!(code, 0);
    assert!(out.is_empty(), "{out}");

    // sync after the edits changes items: hint, but not with --json or --quiet.
    let (code, out, _) = run(d, &["sync", "--json", "--dry-run"]);
    assert_eq!(code, 0);
    assert!(!out.contains(OVERFULL_HINT), "{out}");
    let (code, out, _) = run(d, &["--quiet", "sync"]);
    assert_eq!(code, 0);
    assert!(out.is_empty(), "{out}");
    let (code, out, _) = run(d, &["apply", &ids[3]]);
    assert_eq!(code, 0);
    assert!(out.contains(OVERFULL_HINT), "{out}");
    let (code, out, _) = run(d, &["sync", "--json"]);
    assert_eq!(code, 0);
    assert!(!out.contains(OVERFULL_HINT), "{out}");
    serde_json::from_str::<serde_json::Value>(&out).expect("pure JSON");
    // Once the anchors settle (a `changed` item reads as `anchored` on the next
    // sync), a sync that changes nothing prints no hint.
    run(d, &["sync"]);
    let (_, out, _) = run(d, &["sync"]);
    assert!(!out.contains(OVERFULL_HINT), "{out}");

    // hints = false turns it off.
    let cfg = d.join(".proofback/config.toml");
    let text = std::fs::read_to_string(&cfg).unwrap();
    assert!(text.contains("hints = true"), "{text}");
    std::fs::write(&cfg, text.replace("hints = true", "hints = false")).unwrap();
    std::fs::write(
        d.join("main.tex"),
        std::fs::read_to_string(d.join("main.tex")).unwrap() + "\n",
    )
    .unwrap();
    if let Some(id) = ids.get(4) {
        let (code, out, _) = run(d, &["apply", id]);
        assert_eq!(code, 0);
        assert!(
            out.contains("Applied") && !out.contains(OVERFULL_HINT),
            "{out}"
        );
    }
}

#[test]
fn letter_names_the_changes_pdf() {
    let Some((dir, _review)) = setup() else {
        return;
    };
    let d = dir.path();
    imported(d);
    std::fs::create_dir_all(d.join("build")).unwrap();
    std::fs::write(d.join("build/diff.pdf"), b"%PDF-1.7\n").unwrap();

    let (code, out, err) = run(d, &["letter", "--diff-pdf", "build/diff.pdf"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("The PDF with highlighted changes is `build/diff.pdf`."),
        "{out}"
    );
    let (code, out, err) = run(
        d,
        &[
            "letter",
            "--format",
            "latex",
            "--diff-pdf",
            "build/diff.pdf",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\\texttt{build/diff.pdf}"), "{out}");

    // Absent file.
    let (code, out, err) = run(d, &["letter", "--diff-pdf", "build/missing.pdf"]);
    assert_eq!(code, 3, "{out}");
    assert!(err.contains("not an existing file"), "{err}");

    // Outside the project.
    let outside = tempfile::NamedTempFile::new().unwrap();
    let (code, _, err) = run(
        d,
        &["letter", "--diff-pdf", outside.path().to_str().unwrap()],
    );
    assert_eq!(code, 3);
    assert!(err.contains("outside the project"), "{err}");
    let (code, _, err) = run(d, &["letter", "--diff-pdf", "../x.pdf"]);
    assert_eq!(code, 3, "{err}");

    // Without --diff-pdf the letter has no such sentence; the tip goes to stderr only
    // in projects that use overfull.
    let (_, out, err) = run(d, &["letter"]);
    assert!(
        !out.contains("highlighted changes") && !err.contains("overfull diff"),
        "{err}"
    );
    std::fs::write(d.join("overfull.yml"), "profile: thesis\n").unwrap();
    let (_, out, err) = run(d, &["letter"]);
    assert!(!out.contains("overfull"), "{out}");
    assert!(err.contains("overfull diff --base"), "{err}");
}

/// What `import` does with each PDF annotation subtype. README.md and
/// docs/reference.md carry the same table; `subtype_table_matches_readme` keeps them in step.
const SUBTYPES: &[(&str, &str)] = &[
    ("Highlight", "item"),
    ("StrikeOut", "item"),
    ("Underline", "item"),
    ("Squiggly", "item"),
    ("Caret", "item"),
    ("Text", "item"),
    ("FreeText", "item"),
    ("Ink", "item"),
    ("Square", "item"),
    ("Circle", "item"),
    ("Line", "item"),
    ("Polygon", "item"),
    ("Stamp", "item"),
    ("FileAttachment", "item"),
    ("Sound", "item"),
    ("Link", "skipped"),
    ("Widget", "skipped"),
    ("Watermark", "skipped"),
];

/// Annotations other than popups, counted straight from the PDF objects.
fn count_annotations(pdf: &[u8]) -> usize {
    let doc = lopdf::Document::load_mem(pdf).unwrap();
    let mut n = 0;
    for (_, page) in doc.get_pages() {
        let page = doc.get_dictionary(page).unwrap();
        let Ok(annots) = page.get(b"Annots") else {
            continue;
        };
        let annots = match annots {
            lopdf::Object::Reference(id) => doc.get_object(*id).unwrap().as_array().unwrap(),
            o => o.as_array().unwrap(),
        };
        for a in annots {
            let d = doc.get_dictionary(a.as_reference().unwrap()).unwrap();
            if d.get(b"Subtype").and_then(lopdf::Object::as_name).unwrap() != b"Popup" {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn every_subtype_is_imported_or_reported() {
    let Some((dir, _review)) = setup() else {
        return;
    };
    let d = dir.path();
    let guard = pdfium_lock();
    let pdfium = proofback_pdf::load_pdfium(None).unwrap();
    let base = std::fs::read(d.join("main.pdf")).unwrap();
    let ex = proofback_pdf::TextExtractor::open(&pdfium, &base).unwrap();
    let text = ex.page(3).unwrap();
    // One box per text line on page 3, top to bottom.
    let mut lines: Vec<[f32; 4]> = Vec::new();
    for c in text.chars.iter().filter(|c| c.c.is_alphanumeric()) {
        match lines.last_mut() {
            Some(l) if c.bbox[1] < l[3] && c.bbox[3] > l[1] => {
                *l = [
                    l[0].min(c.bbox[0]),
                    l[1].min(c.bbox[1]),
                    l[2].max(c.bbox[2]),
                    l[3].max(c.bbox[3]),
                ];
            }
            _ => lines.push(c.bbox),
        }
    }
    assert!(lines.len() >= SUBTYPES.len() + 2, "{}", lines.len());
    let mut specs = Vec::new();
    for (i, (subtype, _)) in SUBTYPES.iter().enumerate() {
        let [x0, y0, x1, y1] = lines[i + 1];
        let mid = f32::midpoint(x0, x1);
        let mut s = proofback_pdf::AnnotationSpec::new(3, subtype, [x0, y0, mid, y1]);
        s.nm = Some(format!("sub-{subtype}"));
        s.author = Some("Reviewer 1".into());
        if ["Highlight", "StrikeOut", "Underline", "Squiggly"].contains(subtype) {
            s.quads = vec![[x0, y1, mid, y1, x0, y0, mid, y0]];
        }
        if *subtype == "Ink" {
            // A loop around the left half of the line, without a note.
            s.ink = vec![vec![
                [x0 - 2.0, y0 - 2.0],
                [mid + 2.0, y0 - 2.0],
                [mid + 2.0, y1 + 2.0],
                [x0 - 2.0, y1 + 2.0],
                [x0 - 2.0, y0 - 2.0],
            ]];
        } else if *subtype != "Link" && *subtype != "Widget" {
            s.contents = Some(format!("Note on a {subtype}"));
        }
        specs.push(s);
    }
    drop(guard);
    let pdf = proofback_pdf::write_annotations(&base, &specs).unwrap();
    std::fs::write(d.join("subtypes.pdf"), &pdf).unwrap();
    let total = count_annotations(&pdf);

    assert_eq!(run(d, &["init"]).0, 0);
    let (code, out, err) = run(
        d,
        &[
            "import",
            "subtypes.pdf",
            "--synctex",
            "main.synctex.gz",
            "--round",
            "s",
            "--json",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let items = v["items"].as_array().unwrap();
    let skipped = v["skipped"].as_array().unwrap();
    let skipped_n: u64 = skipped.iter().map(|s| s["count"].as_u64().unwrap()).sum();
    assert_eq!(items.len() as u64 + skipped_n, total as u64, "{out}");
    for s in skipped {
        assert!(
            s["page"].as_u64().unwrap() >= 1 && s["subtype"].is_string(),
            "{s}"
        );
    }

    // Each subtype of the table ends up where the table says.
    let (_, out, _) = run(d, &["list", "--json"]);
    let listed: serde_json::Value = serde_json::from_str(&out).unwrap();
    let rows = listed["items"].as_array().unwrap();
    let round: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(d.join(".proofback/rounds/s.json")).unwrap())
            .unwrap();
    let ritems = round["items"].as_array().unwrap();
    for (subtype, result) in SUBTYPES {
        let item = ritems.iter().find(|i| i["origin"]["subtype"] == *subtype);
        let on_page3 = skipped
            .iter()
            .any(|s| s["subtype"] == *subtype && s["page"] == 3);
        match *result {
            "item" => assert!(item.is_some() && !on_page3, "{subtype} should be an item"),
            _ => assert!(
                item.is_none() && on_page3,
                "{subtype} should be reported as skipped"
            ),
        }
    }

    // The ink item: a comment on whole lines, never exact, with the default body.
    let ink = ritems
        .iter()
        .find(|i| i["origin"]["subtype"] == "Ink")
        .unwrap();
    assert_eq!(ink["kind"], "comment");
    assert_eq!(ink["body"], "(handwritten mark)");
    assert!(
        ink["anchor"]["confidence"] == "line" || ink["anchor"]["confidence"] == "page",
        "{ink}"
    );
    let ink_id = ink["id"].as_str().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["id"] == ink_id && r["location"]["page"] == 3)
    );

    // Human output names the skipped subtypes with counts.
    let (_, out, _) = run(d, &["import", "subtypes.pdf", "--round", "s2"]);
    assert!(
        out.contains("Skipped 1 Watermark annotation(s) on page 3"),
        "{out}"
    );
    assert!(out.contains("Widget annotation(s)"), "{out}");

    // answer puts the reply on the ink annotation, as for a note.
    let (code, _, err) = run(
        d,
        &[
            "resolve",
            ink_id,
            "--status",
            "discuss",
            "--reply",
            "Which line do you mean?",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = run(d, &["answer", "-o", "answered.pdf", "--round", "s"]);
    assert_eq!(code, 0, "{err}");
    let answered = std::fs::read(d.join("answered.pdf")).unwrap();
    let (_, annots) =
        proofback_pdf::read_annotations(&answered, proofback_pdf::Limits::default()).unwrap();
    let ink_idx = annots.iter().position(|a| a.subtype == "Ink").unwrap();
    assert!(
        annots
            .iter()
            .any(|a| a.in_reply_to == Some(ink_idx) && a.contents.contains("Which line"))
    );

    // doctor --pdf lists the subtypes.
    let (_, out, _) = run(d, &["doctor", "--pdf", "subtypes.pdf"]);
    assert!(
        out.contains("1 Ink") && out.contains("skipped:") && out.contains("Watermark"),
        "{out}"
    );
}

#[test]
fn subtype_table_matches_readme() {
    let readme =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"))
            .unwrap();
    let reference = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference.md"),
    )
    .unwrap();
    for doc in [&readme, &reference] {
        for (subtype, result) in SUBTYPES {
            let row = doc
                .lines()
                .find(|l| l.starts_with(&format!("| `{subtype}`")))
                .unwrap_or_else(|| panic!("no row for {subtype}"));
            let cell = row.split('|').nth(2).unwrap().trim();
            assert!(cell.starts_with(result), "{subtype}: {row}");
        }
    }
}

/// `doctor --json` (output schema 2, #25): one object with the Interop v1 fields and
/// a `checks` array; exit code 1 when a check fails, 3 when its input is unreadable.
#[test]
fn doctor_json_and_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // No project at all: the project check fails, which needs action (1).
    let (code, out, err) = run(d, &["doctor", "--json"]);
    assert_eq!(code, 1, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["tool"], "proofback");
    assert_eq!(v["schema_version"], 2);
    let checks = v["checks"].as_array().unwrap();
    assert!(
        checks
            .iter()
            .any(|c| c["check"] == "project" && c["status"] == "fail"),
        "{v}"
    );
    for c in checks {
        assert!(c["status"].is_string() && c["check"].is_string() && c["detail"].is_string());
    }
    // A --pdf that cannot be read is unreadable input (3).
    std::fs::write(d.join("broken.pdf"), b"not a pdf").unwrap();
    let (code, _, err) = run(d, &["doctor", "--pdf", "broken.pdf"]);
    assert_eq!(code, 3, "{err}");
}

/// Mistyped values name the valid ones, and an unknown id points at `list`.
#[test]
fn usage_errors_carry_a_fix_hint() {
    let dir = std::env::temp_dir().join(format!("pb-hint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n").unwrap();
    assert_eq!(run(&dir, &["init"]).0, 0);
    let (code, _, err) = run(&dir, &["list", "--status", "bogus"]);
    assert_eq!(code, 2);
    assert!(err.contains("use one of: open, done, wontfix"), "{err}");
    let (code, _, err) = run(&dir, &["list", "--kind", "bogus"]);
    assert_eq!(code, 2);
    assert!(err.contains("use one of: comment, question"), "{err}");
    let (code, _, err) = run(&dir, &["show", "zzzz"]);
    assert_eq!(code, 2);
    assert!(err.contains("proofback list"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_lists_open_points_whose_text_was_edited() {
    let dir = project_copy();
    let d = dir.path();
    std::fs::write(
        d.join("notes.txt"),
        "- \"the filtering stage approximates the trade-off\" is vague\n",
    )
    .unwrap();
    let (code, _, err) = run(d, &["import", "notes.txt", "--round", "n1"]);
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = run(d, &["status", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["edited_unanswered"].as_array().unwrap().is_empty(),
        "{out}"
    );

    // The author rewrites the quoted phrase but has not replied yet.
    let file = d.join("chapters/ch3-method.tex");
    let tex = std::fs::read_to_string(&file).unwrap();
    assert!(tex.contains("the filtering stage approximates the trade-off"));
    std::fs::write(
        &file,
        tex.replace(
            "the filtering stage approximates the trade-off",
            "the filtering stage balances speed against precision",
        ),
    )
    .unwrap();
    let (code, out, _) = run(d, &["status", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["edited_unanswered"].as_array().unwrap().len(), 1, "{out}");
    let (_, text, _) = run(d, &["status"]);
    assert!(text.contains("edited source text but no reply"), "{text}");
}

/// A SyncTeX file that cannot be parsed costs precision, not the command.
#[test]
fn a_bad_synctex_file_falls_back_to_text() {
    let Some((dir, _review)) = setup() else {
        return;
    };
    let d = dir.path();
    assert_eq!(run(d, &["init"]).0, 0);
    std::fs::write(
        d.join("broken.synctex"),
        "SyncTeX Version:1\n{1\nh-nonsense\n",
    )
    .unwrap();
    let (code, out, err) = run(
        d,
        &[
            "import",
            "review-ch3.pdf",
            "--synctex",
            "broken.synctex",
            "--round",
            "r1",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("ignoring"), "{err}");
    assert!(out.contains("text only"), "{out}");
}
