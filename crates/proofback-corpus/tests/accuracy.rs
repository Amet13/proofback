//! Accuracy gates on the synthetic corpus (`docs/reference.md`, "Accuracy"):
//! - wrong-anchor rate under 1% (with and without SyncTeX);
//! - exact-range recall of at least 90% with SyncTeX;
//! - exact-range recall of at least [`TEXT_ONLY_EXACT_GATE`] without SyncTeX.
//!
//! Needs PDFium; skipped when it is missing unless `PROOFBACK_REQUIRE_PDFIUM=1`.

use std::path::Path;

use proofback_corpus::real::{evaluate_real, load_all, table};
use proofback_corpus::{Fixture, Metrics, evaluate, generate};

/// Exact-range recall without SyncTeX: 3 percentage points below the 98.7% measured
/// when the gate was set (2026-12-01, issue #16).
const TEXT_ONLY_EXACT_GATE: f64 = 0.957;

#[test]
fn accuracy_gates() {
    let Some(pdfium) = proofback_corpus::test_pdfium() else {
        return;
    };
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
    let total_misses: usize = without.misses.values().sum();
    eprintln!(
        "TEXT ONLY, why items are not exact ({total_misses} of {}):",
        without.exact_expected
    );
    let mut misses: Vec<_> = without.misses.iter().collect();
    misses.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (why, n) in misses {
        eprintln!("  {n:>4}  {why}");
    }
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
        without.exact_recall() >= TEXT_ONLY_EXACT_GATE,
        "exact recall text-only {:.3}",
        without.exact_recall()
    );
    assert!(
        with.exact_recall() >= 0.90,
        "exact recall with SyncTeX {:.3}",
        with.exact_recall()
    );
}

/// Real arXiv papers (`fixtures/papers/`), marked at random by `PyMuPDF` with the truth read
/// from TeX: the numbers the README leads with. Gates sit just below what was measured.
#[test]
fn real_papers() {
    let Some(pdfium) = proofback_corpus::test_pdfium() else {
        return;
    };
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let set = load_all(&fixtures.join("papers")).unwrap();
    assert!(set.len() >= 3, "the papers are missing");
    // Measured when the set was added: 97.7% and 95.8% exact, 0.0% and 0.8% wrong
    // (a phrase the paper repeats word for word can point at the other copy).
    for (use_synctex, exact_gate, wrong_gate) in [(true, 0.97, 0.005), (false, 0.95, 0.01)] {
        let report = evaluate_real(&set, &fixtures, &pdfium, use_synctex).unwrap();
        eprintln!("real papers, synctex {use_synctex}:\n{}", table(&report));
        assert!(report.all.exact_recall() >= exact_gate, "{:?}", report.all);
        assert!(report.all.wrong_rate() < wrong_gate, "{:?}", report.all);
    }
}
