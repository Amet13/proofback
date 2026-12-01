//! Handwritten marks (`/Ink`), a separate set with its own metrics (#23): the three
//! forms of [`proofback_corpus::InkForm`] on every fixture. Ink is never exact; the
//! gate is a wrong-anchor rate under 1% with and without SyncTeX.
//!
//! Needs PDFium; skipped when it is missing unless `PROOFBACK_REQUIRE_PDFIUM=1`.

use std::path::Path;

use proofback_corpus::{Fixture, Metrics, evaluate, generate_ink};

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

/// Handwritten marks (`/Ink`), a separate set with its own metrics: never exact, the
/// wrong-anchor rate under 1% with and without SyncTeX.
#[test]
fn ink_set() {
    let Some(pdfium) = pdfium() else { return };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut with = Metrics::default();
    let mut without = Metrics::default();
    for name in ["thesis-long", "article-twocolumn", "thesis-basic"] {
        let fx = Fixture::load(&root.join(name)).unwrap();
        let count = if name == "thesis-basic" { 12 } else { 30 };
        let (pdf, truths) = generate_ink(&fx, &pdfium, count, 7).unwrap();
        assert!(
            truths.len() >= count / 2,
            "{name}: only {} ink marks generated",
            truths.len()
        );
        let (m, items) = evaluate(&fx, &pdfium, &pdf, &truths, true).unwrap();
        // Strokes written as separate annotations became one item each.
        assert_eq!(items.len(), truths.len(), "{name}: merged items");
        assert!(
            items
                .iter()
                .all(|i| i.anchor.confidence != proofback_model::Confidence::Exact)
        );
        if std::env::var_os("PROOFBACK_CORPUS_DEBUG").is_some() {
            for t in &truths {
                let it = items.iter().find(|i| matches!(&i.origin, proofback_model::Origin::Pdf { nm: Some(n), .. } if n == &t.nm));
                eprintln!(
                    "{name} ink truth {}:{:?} -> {:?}",
                    t.file,
                    t.lines,
                    it.map(|i| (
                        &i.anchor.confidence,
                        i.target.as_ref().map(|t| (&t.file, t.line, t.end_line)),
                        &i.anchor.reason
                    ))
                );
            }
        }
        with.merge(&m);
        let (m2, _) = evaluate(&fx, &pdfium, &pdf, &truths, false).unwrap();
        without.merge(&m2);
    }
    for (mode, m) in [("WITH SYNCTEX", &with), ("TEXT ONLY", &without)] {
        eprintln!(
            "INK {mode}: line {:.3}, wrong {:.3}, page {:.3} (n={})",
            m.line_rate(),
            m.wrong_rate(),
            m.page_rate(),
            m.total
        );
        assert!(
            m.wrong_rate() < 0.01,
            "ink wrong-anchor rate {mode} {:.3}",
            m.wrong_rate()
        );
    }
}
