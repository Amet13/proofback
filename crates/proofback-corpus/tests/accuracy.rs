//! Accuracy gates from the plan (§12), on the synthetic corpus:
//! - wrong-anchor rate under 1% (with and without SyncTeX);
//! - exact-range recall of at least 90% with SyncTeX.
//!
//! And on the real-world set in `fixtures/real/` (PDFs annotated in real
//! applications), reported separately:
//! - wrong-anchor rate under 1% (with and without SyncTeX);
//! - exact-range recall of at least [`REAL_EXACT_GATE`] with SyncTeX, once the set has
//!   [`REAL_EXACT_MIN_ITEMS`] items.
//!
//! Needs PDFium; skipped when it is missing unless `PROOFBACK_REQUIRE_PDFIUM=1`.

use std::path::Path;

use proofback_corpus::real::{evaluate_real, load_all, table};
use proofback_corpus::{Fixture, Metrics, evaluate, generate};

/// Exact-range recall the real-world set must reach with SyncTeX.
const REAL_EXACT_GATE: f64 = 0.90;
/// The exact-range gate applies from this many real-world items.
const REAL_EXACT_MIN_ITEMS: usize = 100;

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

#[test]
fn accuracy_gates() {
    let Some(pdfium) = pdfium() else { return };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut with = Metrics::default();
    let mut without = Metrics::default();
    for name in ["thesis-long", "article-twocolumn", "thesis-basic"] {
        let fx = Fixture::load(&root.join(name)).unwrap();
        let count = if name == "thesis-basic" { 16 } else { 120 };
        let (pdf, truths) = generate(&fx, &pdfium, count, 42).unwrap();
        assert!(
            truths.len() >= count / 2,
            "{name}: only {} annotations generated",
            truths.len()
        );
        let (m, items) = evaluate(&fx, &pdfium, &pdf, &truths, true).unwrap();
        if std::env::var_os("PROOFBACK_CORPUS_DEBUG").is_some() {
            for t in &truths {
                let it = items.iter().find(|i| matches!(&i.origin, proofback_model::Origin::Pdf { nm: Some(n), .. } if n == &t.nm));
                eprintln!(
                    "{name} {:?} truth {}:{:?} -> {:?}",
                    t.case,
                    t.file,
                    t.range,
                    it.map(|i| (
                        &i.anchor.confidence,
                        i.target.as_ref().map(|t| (&t.file, &t.range)),
                        &i.anchor.reason
                    ))
                );
            }
        }
        eprintln!("{name} with SyncTeX: {m:?}");
        with.merge(&m);
        let (m2, _) = evaluate(&fx, &pdfium, &pdf, &truths, false).unwrap();
        eprintln!("{name} text only: {m2:?}");
        without.merge(&m2);
    }
    eprintln!(
        "WITH SYNCTEX: exact recall {:.3}, line {:.3}, wrong {:.3}, page {:.3} (n={})",
        with.exact_recall(),
        with.line_rate(),
        with.wrong_rate(),
        with.page_rate(),
        with.total
    );
    eprintln!(
        "TEXT ONLY:    exact recall {:.3}, line {:.3}, wrong {:.3}, page {:.3} (n={})",
        without.exact_recall(),
        without.line_rate(),
        without.wrong_rate(),
        without.page_rate(),
        without.total
    );
    assert!(
        with.wrong_rate() < 0.01,
        "wrong-anchor rate with SyncTeX {:.3}",
        with.wrong_rate()
    );
    assert!(
        without.wrong_rate() < 0.01,
        "wrong-anchor rate text-only {:.3}",
        without.wrong_rate()
    );
    assert!(
        with.exact_recall() >= 0.90,
        "exact recall with SyncTeX {:.3}",
        with.exact_recall()
    );
}

#[test]
fn real_world_set() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let set = load_all(&fixtures.join("real")).unwrap();
    let items: usize = set.iter().map(|r| r.truth.len()).sum();
    if items == 0 {
        eprintln!("real-world set: no data");
        return;
    }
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
