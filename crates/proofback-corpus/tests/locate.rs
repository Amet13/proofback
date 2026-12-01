//! The locator against the import: every synthetic markup annotation (highlight,
//! strike-out, underline, squiggly) asked as a locator query (its page, its
//! rectangle and the text the import read under it) gives the same range and
//! confidence as the import, with and without SyncTeX.
//!
//! Point annotations (carets, sticky notes) have no locator equivalent: a query asks
//! where a position's text comes from, not where to insert or which line a note sits
//! beside.
//!
//! Needs PDFium; skipped when it is missing unless `PROOFBACK_REQUIRE_PDFIUM=1`.

use std::collections::HashMap;
use std::path::Path;

use proofback_anchor::{Input, import, locate};
use proofback_corpus::{Fixture, generate};
use proofback_model::Origin;
use proofback_model::locate::Query;
use proofback_pdf::{Limits, PageText, extract};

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
fn locator_matches_import() {
    let Some(pdfium) = pdfium() else { return };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut compared = 0;
    for name in ["thesis-long", "article-twocolumn", "thesis-basic"] {
        let fx = Fixture::load(&root.join(name)).unwrap();
        let count = if name == "thesis-basic" { 16 } else { 120 };
        let (pdf, _) = generate(&fx, &pdfium, count, 42).unwrap();
        let ex = extract(&pdfium, &pdf, Limits::default()).unwrap();
        let texts: HashMap<u32, PageText> = ex.texts.into_iter().map(|t| (t.page, t)).collect();
        for synctex in [true, false] {
            let input = Input {
                round: "parity",
                annotations: &ex.annotations,
                boxes: &ex.boxes,
                texts: &texts,
                synctex: synctex.then_some(&fx.synctex),
                project_root: &fx.root,
                sources: &fx.sources,
                anonymize: false,
            };
            let items: Vec<_> = import(&input)
                .into_iter()
                .filter(|i| {
                    matches!(&i.origin, Origin::Pdf { subtype, .. }
                        if ["Highlight", "StrikeOut", "Underline", "Squiggly"].contains(&subtype.as_str()))
                })
                .collect();
            let queries: Vec<Query> = items
                .iter()
                .map(|i| match &i.origin {
                    Origin::Pdf {
                        page,
                        rect,
                        marked_text,
                        ..
                    } => Query {
                        page: *page,
                        rect: Some(*rect),
                        text: Some(marked_text.clone()),
                    },
                    _ => unreachable!(),
                })
                .collect();
            let results = locate(&input, &queries);
            let mut differ = Vec::new();
            for ((it, q), r) in items.iter().zip(&queries).zip(&results) {
                let t = it
                    .target
                    .as_ref()
                    .filter(|_| it.anchor.confidence != proofback_model::Confidence::Page);
                let want = (
                    it.anchor.confidence,
                    t.map(|t| (t.file.clone(), t.line, t.column, t.end_line, t.end_column)),
                );
                let got = (
                    r.confidence,
                    r.file.clone().map(|f| {
                        (
                            f,
                            r.line.unwrap(),
                            r.column.unwrap(),
                            r.end_line.unwrap(),
                            r.end_column.unwrap(),
                        )
                    }),
                );
                if want != got {
                    differ.push(format!(
                        "{q:?}: import {want:?} ({}), locate {got:?} ({})",
                        it.anchor.reason, r.reason
                    ));
                }
            }
            compared += items.len();
            assert!(
                differ.is_empty(),
                "{name} synctex={synctex}: {} of {} differ:\n{}",
                differ.len(),
                items.len(),
                differ.join("\n")
            );
        }
    }
    eprintln!("locator equals import on {compared} queries");
    assert!(compared > 300, "{compared}");
}

#[test]
fn locator_without_pdf_text_uses_the_query_text() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/thesis-long");
    let fx = Fixture::load(&root).unwrap();
    let (boxes, _) = proofback_pdf::read_annotations(&fx.pdf, Limits::default()).unwrap();
    let texts = HashMap::new();
    let input = Input {
        round: "locate",
        annotations: &[],
        boxes: &boxes,
        texts: &texts,
        synctex: None,
        project_root: &fx.root,
        sources: &fx.sources,
        anonymize: false,
    };
    // A sentence from the sources, unique and long: exact without PDFium or SyncTeX.
    let (file, src) = fx.sources.files().find(|(f, _)| f.contains("ch3")).unwrap();
    let line = src
        .text
        .lines()
        .find(|l| l.len() > 60 && !l.contains('\\') && !l.contains('$') && !l.contains('~'))
        .unwrap();
    let phrase: String = line
        .split_whitespace()
        .take(6)
        .collect::<Vec<_>>()
        .join(" ");
    let r = locate(
        &input,
        &[
            Query {
                page: 1,
                rect: None,
                text: Some(phrase.clone()),
            },
            Query {
                page: 1,
                rect: None,
                text: Some("zzz qqq not in the sources".into()),
            },
            Query {
                page: 9999,
                rect: None,
                text: Some(phrase.clone()),
            },
            Query {
                page: 1,
                rect: None,
                text: None,
            },
        ],
    );
    if fx
        .sources
        .files()
        .map(|(_, s)| s.find_folded(&phrase.to_lowercase()).len())
        .sum::<usize>()
        == 1
    {
        assert_eq!(r[0].file.as_deref(), Some(file), "{:?}", r[0]);
    }
    assert!(r[0].line.is_some(), "{:?}", r[0]);
    assert_eq!(r[1].confidence, proofback_model::Confidence::Page);
    assert!(r[1].file.is_none() && r[1].line.is_none());
    assert!(r[2].reason.contains("not in the PDF"), "{:?}", r[2]);
    assert!(r[3].reason.contains("invalid query"), "{:?}", r[3]);
}
