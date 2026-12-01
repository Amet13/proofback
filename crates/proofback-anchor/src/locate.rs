//! The locator: a stateless query from a PDF position to a source range, through the
//! same pipeline as [`crate::import`] (SyncTeX candidates, then text alignment), and
//! with the same honesty about confidence (D-14).

use std::collections::HashMap;

use proofback_model::locate::{Location, Query};
use proofback_model::{Confidence, Kind};
use proofback_pdf::{MarkedText, PageBox, PageText, marked_text};
use proofback_tex::fold_str;

use crate::{Anchored, CONTEXT, Input, anchor_marked};

/// Answer each query. `input.annotations` is not used; `input.texts` should hold the
/// text of the queried pages when PDFium is available (queries with `text` work
/// without it). Invalid queries get a `page` result that says why.
pub fn locate(input: &Input<'_>, queries: &[Query]) -> Vec<Location> {
    let boxes: HashMap<u32, &PageBox> = input.boxes.iter().map(|b| (b.page, b)).collect();
    queries
        .iter()
        .map(|q| locate_one(input, &boxes, q))
        .collect()
}

fn locate_one(input: &Input<'_>, boxes: &HashMap<u32, &PageBox>, q: &Query) -> Location {
    if let Err(e) = q.validate() {
        return Location::page_only(format!("invalid query: {e}"));
    }
    let Some(b) = boxes.get(&q.page) else {
        return Location::page_only(format!("page {} is not in the PDF", q.page));
    };
    let page_text = input.texts.get(&q.page);
    let rect_quads: Vec<[f32; 8]> = q.rect.map(quad).into_iter().collect();
    let (marked, quads) = match (q.text.as_deref(), page_text) {
        (Some(t), Some(pt)) => match find_on_page(pt, t, q.rect) {
            Some(found) => found,
            None => (Some(plain(t)), rect_quads),
        },
        (Some(t), None) => (Some(plain(t)), rect_quads),
        (None, Some(pt)) => (
            marked_text(pt, &rect_quads, q.rect.unwrap_or_default(), CONTEXT),
            rect_quads,
        ),
        (None, None) => (None, rect_quads),
    };
    let points: Vec<(f32, f32)> = quads.iter().flat_map(|q| line_points(q, b)).collect();
    to_location(anchor_marked(
        input,
        q.page,
        marked,
        &points,
        false,
        Kind::Highlight,
    ))
}

fn to_location(a: Anchored) -> Location {
    match a.target {
        Some(t) if a.confidence != Confidence::Page => Location {
            file: Some(t.file),
            line: Some(t.line),
            column: Some(t.column),
            end_line: Some(t.end_line),
            end_column: Some(t.end_column),
            confidence: a.confidence,
            reason: a.reason,
        },
        _ => Location::page_only(a.reason),
    }
}

/// Query text with no PDF context around it.
fn plain(t: &str) -> MarkedText {
    MarkedText {
        text: t.to_owned(),
        ..MarkedText::default()
    }
}

/// A quad over `[x0, y0, x1, y1]`, in the point order PDF applications use.
fn quad([x0, y0, x1, y1]: [f32; 4]) -> [f32; 8] {
    [x0, y1, x1, y1, x0, y0, x1, y0]
}

/// Sample points along the middle of a quad, as import samples a highlight.
fn line_points(q: &[f32; 8], b: &PageBox) -> Vec<(f32, f32)> {
    let xs = [q[0], q[2], q[4], q[6]];
    let ys = [q[1], q[3], q[5], q[7]];
    let minx = xs.iter().copied().fold(f32::INFINITY, f32::min);
    let maxx = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let ym = f32::midpoint(
        ys.iter().copied().fold(f32::INFINITY, f32::min),
        ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    );
    [minx + 1.0, f32::midpoint(minx, maxx), maxx - 1.0]
        .into_iter()
        .map(|x| b.to_top_left(x, ym))
        .collect()
}

/// The query text on the page: the occurrence nearest to `rect`, or the only one
/// when there is no `rect`. Returns the marked text with its PDF context (as import
/// reads it) and one quad per text line it covers.
fn find_on_page(
    pt: &PageText,
    text: &str,
    rect: Option<[f32; 4]>,
) -> Option<(Option<MarkedText>, Vec<[f32; 8]>)> {
    let page = fold_str(pt.chars.iter().map(|c| c.c));
    let page_s: String = page.chars.iter().collect();
    let needle: String = fold_str(text.chars()).chars.iter().collect();
    let needle = needle.trim();
    if needle.is_empty() {
        return None;
    }
    // Folded character index of every byte offset at a char boundary.
    let char_at: HashMap<usize, usize> = page_s
        .char_indices()
        .enumerate()
        .map(|(i, (b, _))| (b, i))
        .collect();
    let hits: Vec<(usize, usize)> = page_s
        .match_indices(needle)
        .map(|(b, m)| (char_at[&b], char_at[&b] + m.chars().count()))
        .collect();
    let pick = match rect {
        Some([x0, y0, x1, y1]) => {
            let (cx, cy) = (f32::midpoint(x0, x1), f32::midpoint(y0, y1));
            hits.iter().copied().min_by(|a, b| {
                let d = |h: &(usize, usize)| {
                    let (x, y) = pt.chars[page.origin[h.0]].center();
                    (x - cx).hypot(y - cy)
                };
                d(a).total_cmp(&d(b))
            })?
        }
        None if hits.len() == 1 => hits[0],
        None => return None,
    };
    let (first, last) = (page.origin[pick.0], page.origin[pick.1 - 1]);
    let mut lines: Vec<[f32; 4]> = Vec::new();
    for c in pt.chars[first..=last]
        .iter()
        .filter(|c| !c.c.is_whitespace())
    {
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
    let quads: Vec<[f32; 8]> = lines.into_iter().map(quad).collect();
    let m = marked_text(pt, &quads, [0.0; 4], CONTEXT);
    Some((m, quads))
}
