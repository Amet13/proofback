//! Handwritten marks: `/Ink` annotations, the free strokes a tablet writes.
//!
//! Ink carries no text, so proofback anchors it to the source lines its bounding
//! box covers and never claims an exact character range:
//!
//! - strokes the application wrote as separate annotations are merged when they
//!   share page and author and their boxes are closer than [`INK_MERGE_GAP`];
//! - the text under the box (or, for a margin mark, the text beside it) is aligned
//!   like a highlight, then widened to whole lines and capped at `line`;
//! - a box over more than [`INK_MAX_LINES`] text lines, or in the margin with no text
//!   beside it, is `page` (or `region` when SyncTeX puts it on a figure or table).

use proofback_model::{Confidence, Kind};
use proofback_pdf::{PageBox, PageText, PdfAnnotation, TextChar};

use crate::{
    Anchored, Input, anchor_one, candidates, line_range_of, make_target, region_from_candidates,
};

/// Ink annotations on the same page by the same author whose bounding boxes are
/// closer than this many points form one mark (tablet apps often write one
/// annotation per stroke).
pub const INK_MERGE_GAP: f32 = 12.0;

/// An ink mark that covers more text lines than this is a page-level comment.
pub const INK_MAX_LINES: usize = 6;

/// Body of an ink item whose annotation has no note.
pub const INK_BODY: &str = "(handwritten mark)";

/// Points the box is widened by when collecting the text it covers.
const COVER_PAD: f32 = 2.0;

/// A horizontal gap wider than this splits the text beside a margin mark into runs
/// (wider than a word space, narrower than a column gap).
const RUN_GAP: f32 = 12.0;

/// Bounding box of an ink annotation: its strokes, or its `/Rect` without strokes.
pub fn ink_box(a: &PdfAnnotation) -> [f32; 4] {
    a.ink_bbox().unwrap_or(a.rect)
}

/// Gap in points between two boxes (0 when they touch or overlap).
pub fn box_gap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dx = (a[0] - b[2]).max(b[0] - a[2]).max(0.0);
    let dy = (a[1] - b[3]).max(b[1] - a[3]).max(0.0);
    dx.hypot(dy)
}

/// Union-find root with path halving.
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Group ink annotations into marks. Returns, for every annotation index, the index
/// of the first annotation of its group (itself when it is not ink, or alone).
pub fn merge_groups(annotations: &[PdfAnnotation]) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..annotations.len()).collect();
    let ink: Vec<usize> = annotations
        .iter()
        .enumerate()
        .filter(|(_, a)| a.subtype == "Ink" && a.in_reply_to.is_none())
        .map(|(i, _)| i)
        .collect();
    for (n, &i) in ink.iter().enumerate() {
        for &j in &ink[n + 1..] {
            let (a, b) = (&annotations[i], &annotations[j]);
            if a.page == b.page
                && a.author == b.author
                && box_gap(ink_box(a), ink_box(b)) < INK_MERGE_GAP
            {
                let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                if ri != rj {
                    parent[ri.max(rj)] = ri.min(rj);
                }
            }
        }
    }
    (0..annotations.len())
        .map(|i| root(&mut parent, i))
        .collect()
}

/// One annotation standing for a merged group: the first member with the union of
/// the strokes, the union box and the notes joined.
pub fn merged(annotations: &[PdfAnnotation], groups: &[usize], first: usize) -> PdfAnnotation {
    let mut out = annotations[first].clone();
    let mut notes: Vec<String> = Vec::new();
    for (i, a) in annotations.iter().enumerate() {
        if groups[i] != first {
            continue;
        }
        if i != first {
            out.ink.extend(a.ink.iter().cloned());
            let (r, s) = (out.rect, a.rect);
            out.rect = [
                r[0].min(s[0]),
                r[1].min(s[1]),
                r[2].max(s[2]),
                r[3].max(s[3]),
            ];
        }
        let n = a.contents.trim();
        if !n.is_empty() && !notes.iter().any(|x| x == n) {
            notes.push(n.to_owned());
        }
    }
    out.contents = notes.join("\n");
    out
}

/// Text lines (by vertical overlap) among `chars`, each as its box.
fn lines_of(chars: &[&TextChar]) -> Vec<[f32; 4]> {
    let mut lines: Vec<[f32; 4]> = Vec::new();
    for c in chars {
        let b = c.bbox;
        let mid = f32::midpoint(b[1], b[3]);
        match lines.iter_mut().find(|l| mid > l[1] && mid < l[3]) {
            Some(l) => {
                *l = [
                    l[0].min(b[0]),
                    l[1].min(b[1]),
                    l[2].max(b[2]),
                    l[3].max(b[3]),
                ];
            }
            None => lines.push(b),
        }
    }
    lines
}

/// Anchor a (merged) ink annotation.
pub fn anchor_ink(
    input: &Input<'_>,
    a: &PdfAnnotation,
    b: &PageBox,
    text: Option<&PageText>,
) -> Anchored {
    let [x0, y0, x1, y1] = ink_box(a);
    let (x0, y0, x1, y1) = (
        x0 - COVER_PAD,
        y0 - COVER_PAD,
        x1 + COVER_PAD,
        y1 + COVER_PAD,
    );
    let centre = |c: &TextChar| {
        (
            f32::midpoint(c.bbox[0], c.bbox[2]),
            f32::midpoint(c.bbox[1], c.bbox[3]),
        )
    };
    let chars: Vec<&TextChar> = text
        .map(|t| t.chars.iter().filter(|c| !c.c.is_whitespace()).collect())
        .unwrap_or_default();
    let covered: Vec<&TextChar> = chars
        .iter()
        .copied()
        .filter(|c| {
            let (x, y) = centre(c);
            x >= x0 && x <= x1 && y >= y0 && y <= y1
        })
        .collect();
    let (used, beside) = if covered.is_empty() {
        // A mark in the margin: the text on the same lines, beside it. Only the run
        // of text nearest to the mark counts, so a mark beside one column of a
        // two-column page never reads the other column.
        let mut band: Vec<&TextChar> = chars
            .iter()
            .copied()
            .filter(|c| {
                let (_, y) = centre(c);
                y >= y0 && y <= y1
            })
            .collect();
        band.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
        let mut runs: Vec<Vec<&TextChar>> = Vec::new();
        for c in band {
            match runs.last_mut() {
                Some(r)
                    if c.bbox[0] - r.iter().map(|x| x.bbox[2]).fold(f32::MIN, f32::max)
                        < RUN_GAP =>
                {
                    r.push(c);
                }
                _ => runs.push(vec![c]),
            }
        }
        let dist = |r: &Vec<&TextChar>| {
            let rx0 = r.iter().map(|c| c.bbox[0]).fold(f32::MAX, f32::min);
            let rx1 = r.iter().map(|c| c.bbox[2]).fold(f32::MIN, f32::max);
            (rx0 - x1).max(x0 - rx1).max(0.0)
        };
        let nearest = runs
            .into_iter()
            .min_by(|a, b| dist(a).total_cmp(&dist(b)))
            .unwrap_or_default();
        (nearest, true)
    } else {
        (covered, false)
    };

    if used.is_empty() {
        let mid = b.to_top_left(f32::midpoint(x0, x1), f32::midpoint(y0, y1));
        let cands = candidates(input, a.page, &[mid]);
        if let Some(r) = region_from_candidates(input, &cands) {
            return Anchored {
                reason: format!(
                    "handwritten mark on a {}",
                    r.reason.trim_start_matches("annotation is on a ")
                ),
                ..r
            };
        }
        return page_only(if beside {
            "handwritten mark in the margin with no text beside it; needs a human"
        } else {
            "handwritten mark with no text under it; needs a human"
        });
    }
    let lines = lines_of(&used);
    if lines.len() > INK_MAX_LINES {
        return page_only(&format!(
            "handwritten mark over {} lines (more than {INK_MAX_LINES}); needs a human",
            lines.len()
        ));
    }
    // Align the covered words like a highlight with one quad per line.
    let mut probe = a.clone();
    probe.subtype = "Ink".into();
    probe.quads = lines
        .iter()
        .map(|&[lx0, ly0, lx1, ly1]| {
            let (lx0, lx1) = if beside {
                (lx0, lx1)
            } else {
                (lx0.max(x0), lx1.min(x1))
            };
            [lx0, ly1, lx1, ly1, lx0, ly0, lx1, ly0]
        })
        .collect();
    let r = anchor_one(input, &probe, b, text, Kind::Comment);
    let Some(t) = r.target else {
        return Anchored {
            reason: format!("handwritten mark: {}", r.reason),
            ..r
        };
    };
    if (t.end_line - t.line) as usize >= INK_MAX_LINES.max(lines.len() * 2) {
        // Precision before recall: the text under a few lines of ink cannot match
        // a long stretch of source.
        return page_only(&format!(
            "handwritten mark: the matched source spans lines {}-{}, too many for {} text line(s); needs a human",
            t.line,
            t.end_line,
            lines.len()
        ));
    }
    let src = input.sources.get(&t.file).expect("anchored files exist");
    let start = line_range_of(src, t.range.start).start;
    let end = line_range_of(src, t.range.end.saturating_sub(1).max(t.range.start)).end;
    let confidence = r.confidence.max(Confidence::Line);
    let where_ = if beside { "beside" } else { "over" };
    Anchored {
        target: Some(make_target(&t.file, src, start..end)),
        confidence,
        reason: format!(
            "handwritten mark {where_} {} line(s); {}",
            lines.len(),
            r.reason
        ),
        marked: r.marked,
    }
}

fn page_only(why: &str) -> Anchored {
    Anchored {
        target: None,
        confidence: Confidence::Page,
        reason: why.to_owned(),
        marked: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(page: u32, author: &str, bbox: [f32; 4]) -> PdfAnnotation {
        PdfAnnotation {
            page,
            index: 0,
            subtype: "Ink".into(),
            nm: None,
            author: Some(author.into()),
            contents: String::new(),
            created: None,
            rect: bbox,
            quads: vec![],
            color: None,
            in_reply_to: None,
            intent: None,
            ink: vec![vec![[bbox[0], bbox[1]], [bbox[2], bbox[3]]]],
        }
    }

    #[test]
    fn strokes_merge_below_the_gap_only() {
        let base = [100.0, 100.0, 150.0, 120.0];
        let near = INK_MERGE_GAP - 0.5;
        let far = INK_MERGE_GAP + 0.5;
        let a = [
            ink(1, "R", base),
            ink(1, "R", [150.0 + near, 100.0, 200.0, 120.0]),
            ink(1, "R", [100.0, 120.0 + far, 150.0, 160.0]),
        ];
        assert_eq!(merge_groups(&a), vec![0, 0, 2]);
        // A different page or author never merges.
        let b = [ink(1, "R", base), ink(2, "R", base), ink(1, "S", base)];
        assert_eq!(merge_groups(&b), vec![0, 1, 2]);
        // Chains merge: 0-1 near, 1-2 near, 0-2 far.
        let c = [
            ink(1, "R", [0.0, 0.0, 10.0, 10.0]),
            ink(1, "R", [15.0, 0.0, 25.0, 10.0]),
            ink(1, "R", [30.0, 0.0, 40.0, 10.0]),
        ];
        assert_eq!(merge_groups(&c), vec![0, 0, 0]);
        let m = merged(&c, &merge_groups(&c), 0);
        assert_eq!(m.ink.len(), 3);
        let b = ink_box(&m);
        assert!(
            b.iter()
                .zip([0.0, 0.0, 40.0, 10.0])
                .all(|(x, y)| (x - y).abs() < 1e-6),
            "{b:?}"
        );
    }

    #[test]
    fn gap_is_euclidean_between_edges() {
        assert!((box_gap([0.0, 0.0, 1.0, 1.0], [4.0, 5.0, 6.0, 6.0]) - 5.0).abs() < 1e-6);
        assert!(box_gap([0.0, 0.0, 10.0, 10.0], [5.0, 5.0, 20.0, 20.0]).abs() < f32::EPSILON);
    }

    /// A page with one source line per text line, 12 pt apart, 5 pt per character,
    /// starting at x = 100 (a left margin of 100 pt).
    fn page(lines: &[&str]) -> (crate::Sources, PageText) {
        let mut chars = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let y1 = 700.0 - 12.0 * i as f32;
            for (k, c) in l.chars().chain(std::iter::once('\n')).enumerate() {
                let x = 100.0 + 5.0 * k as f32;
                chars.push(TextChar {
                    c,
                    bbox: [x, y1 - 9.0, x + 5.0, y1],
                });
            }
        }
        let src = lines.join("\n") + "\n";
        (
            crate::Sources::new(vec![("main.tex".to_owned(), src)]),
            PageText { page: 1, chars },
        )
    }

    fn run(sources: &crate::Sources, text: &PageText, bbox: [f32; 4]) -> Anchored {
        let texts = std::collections::HashMap::from([(1, text.clone())]);
        let boxes = [PageBox {
            page: 1,
            media: [0.0, 0.0, 612.0, 792.0],
        }];
        let a = [ink(1, "R", bbox)];
        let input = Input {
            round: "t",
            annotations: &a,
            boxes: &boxes,
            texts: &texts,
            synctex: None,
            project_root: std::path::Path::new("."),
            sources,
            anonymize: false,
        };
        anchor_ink(&input, &a[0], &boxes[0], texts.get(&1))
    }

    const WORDS: [&str; 10] = [
        "amber falcon crosses",
        "brisk harbour lantern",
        "cobalt meadow riddle",
        "dusky orchard signal",
        "ember quartz voyage",
        "frosty walnut beacon",
        "gentle yonder copper",
        "hollow zephyr marble",
        "ivory tundra pebble",
        "jolly saffron canyon",
    ];

    /// Box over text lines `first..=last` (0-based), words only.
    fn over(first: usize, last: usize) -> [f32; 4] {
        let top = 700.0 - 12.0 * first as f32;
        let bottom = 700.0 - 12.0 * last as f32 - 9.0;
        [100.0, bottom, 190.0, top]
    }

    #[test]
    fn ink_points_at_whole_lines_never_exact() {
        let (sources, text) = page(&WORDS);
        let r = run(&sources, &text, over(2, 3));
        assert_eq!(r.confidence, Confidence::Line, "{}", r.reason);
        let t = r.target.unwrap();
        assert_eq!((t.line, t.end_line), (3, 4), "{}", r.reason);
        assert_eq!(t.column, 1);
        assert_eq!(t.quote.exact, "cobalt meadow riddle\ndusky orchard signal");
    }

    #[test]
    fn ink_over_too_many_lines_is_page() {
        let (sources, text) = page(&WORDS);
        let r = run(&sources, &text, over(1, INK_MAX_LINES));
        assert_eq!(r.confidence, Confidence::Line, "{}", r.reason);
        let r = run(&sources, &text, over(1, INK_MAX_LINES + 1));
        assert_eq!(r.confidence, Confidence::Page, "{}", r.reason);
        assert!(r.target.is_none());
    }

    #[test]
    fn margin_marks_use_the_text_beside_them() {
        let (sources, text) = page(&WORDS);
        // A tick in the right margin beside line 5.
        let y1 = 700.0 - 12.0 * 4.0;
        let r = run(&sources, &text, [520.0, y1 - 8.0, 540.0, y1 - 1.0]);
        assert_eq!(r.confidence, Confidence::Line, "{}", r.reason);
        assert_eq!(r.target.unwrap().line, 5);
        // Below the last line: no text beside it.
        let r = run(&sources, &text, [520.0, 100.0, 540.0, 120.0]);
        assert_eq!(r.confidence, Confidence::Page, "{}", r.reason);
    }

    #[test]
    fn margin_marks_read_only_the_nearest_column() {
        // Two columns on one baseline: left at x = 100, right at x = 330.
        let left = ["amber falcon crosses", "brisk harbour lantern"];
        let right = ["cobalt meadow riddle", "dusky orchard signal"];
        let mut chars = Vec::new();
        for (i, (l, r)) in left.iter().zip(right).enumerate() {
            let y1 = 700.0 - 12.0 * i as f32;
            for (x0, s) in [(100.0, *l), (330.0, r)] {
                for (k, c) in s.chars().chain(std::iter::once('\n')).enumerate() {
                    let x = x0 + 5.0 * k as f32;
                    chars.push(TextChar {
                        c,
                        bbox: [x, y1 - 9.0, x + 5.0, y1],
                    });
                }
            }
        }
        let src = "amber falcon crosses\nbrisk harbour lantern\n\ncobalt meadow riddle\ndusky orchard signal\n";
        let sources = crate::Sources::new(vec![("main.tex".to_owned(), src.to_owned())]);
        let text = PageText { page: 1, chars };
        // A bar in the right margin beside the second line.
        let r = run(
            &sources,
            &text,
            [460.0, 700.0 - 12.0 - 8.0, 470.0, 700.0 - 12.0 - 1.0],
        );
        assert_eq!(r.confidence, Confidence::Line, "{}", r.reason);
        assert_eq!(r.target.unwrap().quote.exact, "dusky orchard signal");
    }

    use proptest::prelude::*;

    fn rect() -> impl Strategy<Value = [f32; 4]> {
        (0f32..600.0, 0f32..800.0, 0f32..80.0, 0f32..80.0)
            .prop_map(|(x, y, w, h)| [x, y, x + w, y + h])
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 1000, ..ProptestConfig::default() })]

        #[test]
        fn box_gap_is_symmetric_and_non_negative(a in rect(), b in rect()) {
            let g = box_gap(a, b);
            prop_assert!(g >= 0.0 && g.is_finite());
            prop_assert!((g - box_gap(b, a)).abs() < 1e-4);
            prop_assert!(box_gap(a, a) == 0.0);
        }

        #[test]
        fn groups_are_stable_partitions(
            marks in proptest::collection::vec((1u32..3, 0usize..2, rect()), 0..12)
        ) {
            let a: Vec<PdfAnnotation> = marks
                .iter()
                .map(|(p, au, r)| ink(*p, ["R", "S"][*au], *r))
                .collect();
            let g = merge_groups(&a);
            prop_assert_eq!(g.len(), a.len());
            for (i, &r) in g.iter().enumerate() {
                // The representative is the earliest member and represents itself.
                prop_assert!(r <= i);
                prop_assert_eq!(g[r], r);
                // Members share page and author.
                prop_assert_eq!(a[i].page, a[r].page);
                prop_assert_eq!(&a[i].author, &a[r].author);
            }
            // Merging a group yields a box covering every member.
            for first in (0..a.len()).filter(|&i| g[i] == i) {
                let m = merged(&a, &g, first);
                let b = ink_box(&m);
                for (i, x) in a.iter().enumerate().filter(|(i, _)| g[*i] == first) {
                    let xb = ink_box(x);
                    prop_assert!(
                        b[0] <= xb[0] + 1e-3 && b[1] <= xb[1] + 1e-3
                            && b[2] >= xb[2] - 1e-3 && b[3] >= xb[3] - 1e-3,
                        "member {} outside union", i
                    );
                }
            }
        }
    }
}
