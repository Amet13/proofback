//! The real-world set in `fixtures/real/` (PDFs annotated in real applications),
//! reported separately from the synthetic corpus, with its gates (plan §12):
//! - wrong-anchor rate under 1% (with and without SyncTeX);
//! - exact-range recall of at least [`REAL_EXACT_GATE`] with SyncTeX, once the set has
//!   [`REAL_EXACT_MIN_ITEMS`] items.
//!
//! And the harness itself on a sample donation made from the synthetic generator:
//! loading, scoring, the per-application table and the donation checks.
//! Needs PDFium; skipped when it is missing unless `PROOFBACK_REQUIRE_PDFIUM=1`.

use std::path::{Path, PathBuf};

use proofback_corpus::real::{
    AnnotationRef, PDF, RealTruth, TruthFile, evaluate_real, load_all, table, validate_dir,
};
use proofback_corpus::{Case, Fixture, generate};

/// Exact-range recall the real-world set must reach with SyncTeX.
const REAL_EXACT_GATE: f64 = 0.90;
/// The exact-range gate applies from this many real-world items.
const REAL_EXACT_MIN_ITEMS: usize = 100;
use proofback_model::Kind;

/// PDFium is not thread-safe (pdfium-render's `thread_safe` feature is off), and
/// the tests of this file run on parallel threads: each test that uses PDFium holds
/// this lock for its whole run.
static PDFIUM: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pdfium_lock() -> std::sync::MutexGuard<'static, ()> {
    PDFIUM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn pdfium() -> Option<pdfium_render::prelude::Pdfium> {
    match proofback_pdf::load_pdfium(None) {
        Ok(p) => Some(p),
        Err(e) if std::env::var_os("PROOFBACK_REQUIRE_PDFIUM").is_none() => {
            eprintln!("skipping: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Set every annotation author (`/T`) to `author`, and the document `/Author`.
fn set_authors(pdf: &[u8], author: &str, doc_author: Option<&str>) -> Vec<u8> {
    let mut doc = lopdf::Document::load_mem(pdf).unwrap();
    for obj in doc.objects.values_mut() {
        if let Ok(d) = obj.as_dict_mut()
            && d.get(b"Subtype")
                .is_ok_and(|s| s.as_name().is_ok_and(|n| n != b"Popup"))
            && d.has(b"T")
        {
            d.set("T", lopdf::Object::string_literal(author));
        }
    }
    let info_id = doc.add_object(lopdf::dictionary! {});
    if let Some(a) = doc_author {
        doc.get_object_mut(info_id)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Author", lopdf::Object::string_literal(a));
    }
    doc.trailer.set("Info", lopdf::Object::Reference(info_id));
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

/// A donation directory `<tmp>/real/sample` built from `thesis-basic`.
fn sample(pdfium: &pdfium_render::prelude::Pdfium, tmp: &Path) -> (PathBuf, usize) {
    let fx = Fixture::load(&fixtures().join("thesis-basic")).unwrap();
    let (pdf, truths) = generate(&fx, pdfium, 16, 9).unwrap();
    let items: Vec<RealTruth> = truths
        .iter()
        .map(|t| {
            let src = fx.sources.get(&t.file).unwrap();
            let (line, column) = src.line_col(t.range.start);
            let (end_line, end_column) = src.line_col(t.range.end);
            RealTruth {
                annotation: AnnotationRef {
                    nm: Some(t.nm.clone()),
                    page: None,
                    rect: None,
                },
                file: t.file.clone(),
                line,
                column,
                end_line,
                end_column,
                kind: match t.case {
                    Case::Highlight => Kind::Highlight,
                    Case::HighlightNote | Case::StickyNote | Case::Squiggly | Case::Ink => {
                        Kind::Comment
                    }
                    Case::Delete => Kind::Delete,
                    Case::Replace => Kind::Replace,
                    Case::Question => Kind::Question,
                    Case::Insert => Kind::Insert,
                },
            }
        })
        .collect();
    let dir = tmp.join("real/sample");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("manifest.toml"),
        "app = \"Sample App\"\napp_version = \"1.0\"\nos = \"Linux\"\nproject = \"thesis-basic\"\ncommit = \"fba95d5\"\nlicense = \"CC-BY-4.0\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("truth.json"),
        serde_json::to_string_pretty(&TruthFile {
            items: items.clone(),
        })
        .unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join(PDF), set_authors(&pdf, "Reviewer 1", None)).unwrap();
    (dir, items.len())
}

#[test]
fn empty_set_loads_as_no_data() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(load_all(&tmp.path().join("missing")).unwrap().is_empty());
    assert!(load_all(tmp.path()).unwrap().is_empty());
}

#[test]
fn sample_donation_is_scored_per_app() {
    let _pdfium = pdfium_lock();
    let Some(pdfium) = pdfium() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let (_, n) = sample(&pdfium, tmp.path());
    let set = load_all(&tmp.path().join("real")).unwrap();
    assert_eq!(set.len(), 1);
    assert_eq!(set[0].manifest.app, "Sample App");
    let report = evaluate_real(&set, &fixtures(), &pdfium, true).unwrap();
    let t = table(&report);
    eprintln!("{t}");
    assert!(
        t.contains("Sample App") && t.lines().last().unwrap().starts_with("all"),
        "{t}"
    );
    assert_eq!(report.all.total, n);
    assert_eq!(report.all.missing, 0);
    assert!(report.all.wrong_rate() < 0.01, "{:?}", report.all);
    assert!(report.all.exact_correct >= n / 2, "{:?}", report.all);
    assert!(report.kind_correct >= n / 2, "{}", report.kind_correct);
}

#[test]
fn validation_accepts_a_clean_donation_and_rejects_names() {
    let _pdfium = pdfium_lock();
    let Some(pdfium) = pdfium() else { return };
    let tmp = tempfile::tempdir().unwrap();
    // The checks look for the project next to fixtures/real.
    let root = tmp.path().join("fixtures");
    std::fs::create_dir_all(root.join("thesis-basic")).unwrap();
    std::fs::write(root.join("thesis-basic/main.tex"), "").unwrap();
    let (dir, n) = sample(&pdfium, &root);
    let ok = validate_dir(&dir).unwrap();
    assert_eq!(ok.items, n);
    assert!(ok.annotations >= n);

    let pdf = std::fs::read(dir.join(PDF)).unwrap();
    std::fs::write(
        dir.join(PDF),
        set_authors(&pdf, "Reviewer 1", Some("Jane Doe")),
    )
    .unwrap();
    let errs = validate_dir(&dir).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.contains("names an author") && e.contains("Jane Doe")),
        "{errs:?}"
    );

    std::fs::write(dir.join(PDF), set_authors(&pdf, "Prof. Hale", None)).unwrap();
    let errs = validate_dir(&dir).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("Prof. Hale")), "{errs:?}");

    std::fs::write(dir.join(PDF), &pdf).unwrap();
    std::fs::write(
        dir.join("truth.json"),
        "{\"items\": [{\"file\": \"x.tex\"}]}",
    )
    .unwrap();
    assert!(
        validate_dir(&dir)
            .unwrap_err()
            .iter()
            .any(|e| e.contains("truth.json"))
    );
    std::fs::write(dir.join("manifest.toml"), "app = \"X\"\n").unwrap();
    assert!(
        validate_dir(&dir)
            .unwrap_err()
            .iter()
            .any(|e| e.contains("manifest.toml"))
    );
    std::fs::write(dir.join(PDF), b"not a pdf").unwrap();
    assert!(
        validate_dir(&dir)
            .unwrap_err()
            .iter()
            .any(|e| e.contains("review.pdf"))
    );
}

#[test]
fn manifest_and_truth_rules() {
    use proofback_corpus::real::{parse_manifest, parse_truth};
    let good = "app = \"A\"\napp_version = \"1\"\nos = \"macOS\"\nproject = \"thesis-basic\"\ncommit = \"abcdef0\"\nlicense = \"CC-BY-4.0\"\n";
    assert!(parse_manifest(good).is_ok());
    assert!(parse_manifest(&good.replace("CC-BY-4.0", "MIT")).is_err());
    assert!(parse_manifest(&good.replace("thesis-basic", "../etc")).is_err());
    assert!(parse_manifest(&good.replace("abcdef0", "main")).is_err());
    assert!(parse_manifest(&format!("{good}extra = 1\n")).is_err());
    let entry = |file: &str, a: &str| {
        format!(
            "{{\"items\": [{{\"annotation\": {a}, \"file\": \"{file}\", \"line\": 3, \"column\": 1, \"end_line\": 3, \"end_column\": 5, \"kind\": \"delete\"}}]}}"
        )
    };
    assert!(parse_truth(&entry("ch/a.tex", "{\"nm\": \"x\"}")).is_ok());
    assert!(parse_truth(&entry("ch/a.tex", "{\"page\": 2, \"rect\": [1, 2, 3, 4]}")).is_ok());
    assert!(parse_truth(&entry("ch/a.tex", "{\"page\": 2}")).is_err());
    assert!(parse_truth(&entry("../a.tex", "{\"nm\": \"x\"}")).is_err());
    assert!(parse_truth(&entry("/a.tex", "{\"nm\": \"x\"}")).is_err());
    assert!(parse_truth(&entry("a.tex", "{\"nm\": \"x\"}").replace("delete", "smite")).is_err());
}

#[test]
fn real_world_set() {
    let fixtures = fixtures();
    let set = load_all(&fixtures.join("real")).unwrap();
    let items: usize = set.iter().map(|r| r.truth.len()).sum();
    if items == 0 {
        eprintln!("real-world set: no data");
        return;
    }
    let _pdfium = pdfium_lock();
    let Some(pdfium) = pdfium() else { return };
    let with = evaluate_real(&set, &fixtures, &pdfium, true).unwrap();
    let without = evaluate_real(&set, &fixtures, &pdfium, false).unwrap();
    eprintln!(
        "real-world set: {} PDFs, {items} items\nWITH SYNCTEX\n{}\nTEXT ONLY\n{}\nkind correct {}/{items}",
        set.len(),
        table(&with),
        table(&without),
        with.kind_correct
    );
    assert!(
        with.all.wrong_rate() < 0.01,
        "real-world wrong-anchor rate with SyncTeX {:.3}",
        with.all.wrong_rate()
    );
    assert!(
        without.all.wrong_rate() < 0.01,
        "real-world wrong-anchor rate text-only {:.3}",
        without.all.wrong_rate()
    );
    if items >= REAL_EXACT_MIN_ITEMS {
        assert!(
            with.all.exact_recall() >= REAL_EXACT_GATE,
            "real-world exact recall with SyncTeX {:.3}",
            with.all.exact_recall()
        );
    }
}
