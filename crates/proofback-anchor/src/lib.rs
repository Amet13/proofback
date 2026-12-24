//! The matching pipeline: reviewer annotations in, anchored feedback items out.
//!
//! For each annotation:
//! 1. read the marked text (and context) from the PDF text layer;
//! 2. narrow the search to a few source lines with SyncTeX (when available);
//! 3. align the marked text against the normalised source, treating references
//!    and inline maths as wildcards;
//! 4. map the hit back to an exact source byte range;
//! 5. classify the item and score the confidence honestly.
//!
//! Principle: precision before recall. A hit is only `exact` when it is unique;
//! otherwise the item drops to `line`, `region` or `page`.

pub mod align;
mod bibliography;
mod classify;
pub mod ink;
mod locate;
pub mod sources;

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::Path;

use proofback_model::{
    Anchor, AnchorState, ByteRange, Confidence, Item, ItemId, Kind, Origin, Quote, Reply, Status,
    Suggestion, Target,
};
use proofback_pdf::{MarkedText, PageBox, PageText, PdfAnnotation, marked_text};
use proofback_synctex::{SyncTex, resolve_input};
use proofback_tex::{BlockKind, fold_str};

pub use classify::{Classified, classify};
pub use locate::locate;
pub use sources::{SourceFile, Sources};

/// Characters of PDF context read on each side of the marked text.
const CONTEXT: usize = 40;
/// Characters of source context stored in quote selectors.
const QUOTE_CONTEXT: usize = 32;

/// Without SyncTeX, a match counts as "long" (`docs/reference.md`, "Without SyncTeX") from this many folded
/// characters; a shorter unique match is capped at `line`.
pub const LONG_MATCH_CHARS: usize = 20;

/// Everything needed to anchor one review.
#[derive(Debug)]
pub struct Input<'a> {
    pub round: &'a str,
    pub annotations: &'a [PdfAnnotation],
    pub boxes: &'a [PageBox],
    /// Page text for every page that carries annotations.
    pub texts: &'a HashMap<u32, PageText>,
    pub synctex: Option<&'a SyncTex>,
    /// Root used to resolve SyncTeX input paths.
    pub project_root: &'a Path,
    pub sources: &'a Sources,
    pub anonymize: bool,
}

/// Result of anchoring one annotation, before it becomes an [`Item`].
#[derive(Debug, Clone, PartialEq)]
pub struct Anchored {
    pub target: Option<Target>,
    pub confidence: Confidence,
    pub reason: String,
    pub marked: String,
}

/// Anchor every annotation and build items. Replies become threads on their parent.
pub fn import(input: &Input<'_>) -> Vec<Item> {
    let boxes: HashMap<u32, &PageBox> = input.boxes.iter().map(|b| (b.page, b)).collect();
    let mut authors: BTreeMap<String, String> = BTreeMap::new();
    let mut author_name = |a: &Option<String>| -> Option<String> {
        let a = a.as_ref()?.trim();
        if a.is_empty() {
            return None;
        }
        if !input.anonymize {
            return Some(a.to_owned());
        }
        let n = authors.len() + 1;
        Some(
            authors
                .entry(a.to_owned())
                .or_insert_with(|| format!("Reviewer {n}"))
                .clone(),
        )
    };

    let mut items: Vec<Item> = Vec::new();
    let mut index_of: HashMap<usize, usize> = HashMap::new();
    let mut taken: std::collections::HashSet<ItemId> = std::collections::HashSet::new();
    // Ink strokes written as separate annotations form one mark.
    let groups = ink::merge_groups(input.annotations);
    // Parents first, so replies can attach.
    for (ai, a) in input.annotations.iter().enumerate() {
        if a.in_reply_to.is_some() {
            continue;
        }
        if groups[ai] != ai {
            // Part of an ink mark that starts at an earlier annotation.
            if let Some(&item) = index_of.get(&groups[ai]) {
                index_of.insert(ai, item);
            }
            continue;
        }
        let Some(page_box) = boxes.get(&a.page) else {
            continue;
        };
        let text = input.texts.get(&a.page);
        let ink_mark = (a.subtype == "Ink").then(|| ink::merged(input.annotations, &groups, ai));
        let a = ink_mark.as_ref().unwrap_or(a);
        let class = classify(a);
        let anchored = if ink_mark.is_some() {
            ink::anchor_ink(input, a, page_box, text)
        } else {
            anchor_one(input, a, page_box, text, class.kind)
        };
        let identity = a.nm.clone().map_or_else(
            || format!("{}:{}:{}", a.page, a.subtype, a.index),
            |nm| format!("nm:{nm}"),
        );
        let id = ItemId::derive_unique(input.round, &identity, |id| taken.contains(id));
        taken.insert(id.clone());
        let kind = if anchored.confidence == Confidence::Region
            && matches!(class.kind, Kind::Highlight | Kind::Comment | Kind::General)
        {
            Kind::Figure
        } else {
            class.kind
        };
        index_of.insert(ai, items.len());
        items.push(Item {
            id,
            round: input.round.to_owned(),
            kind,
            author: author_name(&a.author),
            created: a.created.clone(),
            body: if ink_mark.is_some() && a.contents.trim().is_empty() {
                ink::INK_BODY.to_owned()
            } else {
                a.contents.trim().to_owned()
            },
            suggestion: class.suggestion,
            target: anchored.target,
            anchor: Anchor {
                state: AnchorState::Anchored,
                confidence: anchored.confidence,
                reason: anchored.reason,
                pending: None,
            },
            origin: Origin::Pdf {
                page: a.page,
                subtype: a.subtype.clone(),
                nm: a.nm.clone(),
                quads: a.quads.iter().map(|q| q.map(round2)).collect(),
                rect: a.rect.map(round2),
                marked_text: anchored.marked,
                color: a.color.clone(),
            },
            status: Status::Open,
            replies: Vec::new(),
            resolution: proofback_model::Resolution::default(),
            thread: Vec::new(),
        });
    }
    for a in input.annotations.iter().filter(|a| a.in_reply_to.is_some()) {
        let mut parent = a.in_reply_to;
        // Follow reply chains to the root.
        for _ in 0..32 {
            match parent
                .and_then(|p| input.annotations.get(p))
                .and_then(|p| p.in_reply_to)
            {
                Some(next) => parent = Some(next),
                None => break,
            }
        }
        if let Some(&idx) = parent.and_then(|p| index_of.get(&p))
            && !a.contents.trim().is_empty()
        {
            items[idx].thread.push(Reply {
                author: author_name(&a.author).unwrap_or_else(|| "unknown".into()),
                body: a.contents.trim().to_owned(),
                at: a.created.clone().unwrap_or_default(),
            });
        }
    }
    items
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// SyncTeX candidates mapped to project files: `(file, line, score)`, best first.
fn candidates(input: &Input<'_>, page: u32, points: &[(f32, f32)]) -> Vec<(String, u32, f32)> {
    let Some(st) = input.synctex else {
        return Vec::new();
    };
    let mut tag_files: HashMap<u32, Option<String>> = HashMap::new();
    let mut acc: HashMap<(String, u32), f32> = HashMap::new();
    for &(x, y) in points {
        for c in st.inverse(page, x, y) {
            let file = tag_files
                .entry(c.tag)
                .or_insert_with(|| {
                    let p = st.input(c.tag)?;
                    let rel = resolve_input(input.project_root, p)?;
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    input.sources.is_text(&rel).then_some(rel)
                })
                .clone();
            if let Some(file) = file {
                *acc.entry((file, c.line)).or_insert(0.0) += c.score;
            }
        }
    }
    let mut v: Vec<(String, u32, f32)> = acc.into_iter().map(|((f, l), s)| (f, l, s)).collect();
    v.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
    v
}

/// Points (in SyncTeX's top-left coordinates) sampled from an annotation.
fn sample_points(a: &PdfAnnotation, b: &PageBox) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    if a.quads.is_empty() {
        let [x0, y0, x1, y1] = a.rect;
        pts.push(b.to_top_left(f32::midpoint(x0, x1), f32::midpoint(y0, y1)));
    } else {
        for q in &a.quads {
            let xs = [q[0], q[2], q[4], q[6]];
            let ys = [q[1], q[3], q[5], q[7]];
            let (minx, maxx) = (
                xs.iter().copied().fold(f32::INFINITY, f32::min),
                xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            );
            let (miny, maxy) = (
                ys.iter().copied().fold(f32::INFINITY, f32::min),
                ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            );
            let ym = f32::midpoint(miny, maxy);
            for x in [minx + 1.0, f32::midpoint(minx, maxx), maxx - 1.0] {
                pts.push(b.to_top_left(x, ym));
            }
        }
    }
    pts
}

fn anchor_one(
    input: &Input<'_>,
    a: &PdfAnnotation,
    b: &PageBox,
    text: Option<&PageText>,
    kind: Kind,
) -> Anchored {
    let is_point = matches!(
        a.subtype.as_str(),
        "Text" | "FreeText" | "Caret" | "Stamp" | "FileAttachment" | "Sound"
    );
    // Caret: an insertion point between two characters.
    if a.subtype == "Caret"
        && let Some(t) = text
        && let Some(r) = anchor_caret(input, a, b, t)
    {
        return r;
    }
    let marked: Option<MarkedText> = if is_point {
        text.and_then(|t| nearest_line_text(t, a))
    } else {
        text.and_then(|t| marked_text(t, &a.quads, a.rect, CONTEXT))
    };
    let mut points = sample_points(a, b);
    if is_point && let (Some(t), Some(m)) = (text, &marked) {
        // Anchor point notes on the text line next to them, not the margin.
        if let Some(c) = t.chars.get(m.start) {
            points = vec![b.to_top_left(
                f32::midpoint(c.bbox[0], c.bbox[2]),
                f32::midpoint(c.bbox[1], c.bbox[3]),
            )];
        }
    }
    anchor_marked(input, a.page, marked, &points, is_point, kind)
}

/// The shared core of [`anchor_one`] and [`locate`]: anchor marked text (or
/// nothing) found near `points` (SyncTeX coordinates) on `page`.
fn anchor_marked(
    input: &Input<'_>,
    page: u32,
    marked: Option<MarkedText>,
    points: &[(f32, f32)],
    is_point: bool,
    kind: Kind,
) -> Anchored {
    let cands = candidates(input, page, points);
    let marked_str = marked.as_ref().map(|m| m.text.clone()).unwrap_or_default();

    // Figures, tables and display maths: nothing to align, point at the block.
    let has_text = marked
        .as_ref()
        .is_some_and(|m| m.text.chars().filter(|c| c.is_alphanumeric()).count() >= 2);
    if !has_text || matches!(kind, Kind::Figure | Kind::Math) {
        if let Some(r) = region_from_candidates(input, &cands) {
            return Anchored {
                marked: marked_str,
                ..r
            };
        }
        return fallback(input, &cands, marked_str, "no text under the annotation");
    }
    let m = marked.expect("checked above");
    // For point notes: (focus offset, window length) in PDF characters.
    let point_focus = is_point.then(|| (m.start.saturating_sub(m.end), m.text.chars().count()));
    let found = if cands.is_empty() {
        // With SyncTeX, no candidate means text from outside the project (a bibliography).
        let near = || Near::find(input, &m).and_then(|near| near.align(input, &m));
        align_text_only(input, &m).or_else(|| input.synctex.is_none().then(near).flatten())
    } else {
        align_in_windows(input, &m, &cands).or_else(|| align_before(input, &m, &cands))
    };
    match found {
        Some((file, range, mut confidence, reason)) => {
            if is_point && confidence == Confidence::Exact {
                // A note beside a line refers to the line, not to exact characters.
                confidence = Confidence::Line;
            }
            let src = input.sources.get(&file).expect("candidate files exist");
            let range = if is_point {
                // The note refers to the line of the character nearest to it.
                let m = point_focus.unwrap_or((0, 1));
                let focus = range.start + (range.end - range.start) * m.0 / m.1.max(1);
                line_range_of(src, focus.min(range.end))
            } else {
                range
            };
            Anchored {
                target: Some(make_target(&file, src, range)),
                confidence,
                reason,
                marked: marked_str,
            }
        }
        None => cands
            .is_empty()
            .then(|| bibliography::find(input.sources, &m))
            .flatten()
            .map_or_else(
                || {
                    fallback(
                        input,
                        &cands,
                        marked_str.clone(),
                        "marked text not found in the source",
                    )
                },
                |(target, key)| Anchored {
                    target: Some(target),
                    confidence: Confidence::Line,
                    reason: format!("bibliography entry `{key}`"),
                    marked: marked_str.clone(),
                },
            ),
    }
}

/// Characters of the line next to a note, centred on the character nearest to it.
const NOTE_WINDOW: usize = 30;

/// For notes placed next to text: a window of the nearest text line, centred on the
/// character closest to the note. `start..end` is that focus character.
fn nearest_line_text(t: &PageText, a: &PdfAnnotation) -> Option<MarkedText> {
    // Viewers place a note's icon with its top-left corner at the clicked point.
    let cx = a.rect[0];
    let cy = a.rect[3] - 2.0;
    let dist = |c: &proofback_pdf::TextChar| {
        (f32::midpoint(c.bbox[1], c.bbox[3]) - cy).abs() * 4.0
            + (f32::midpoint(c.bbox[0], c.bbox[2]) - cx).abs()
    };
    let best = t
        .chars
        .iter()
        .enumerate()
        .filter(|(_, c)| c.c.is_alphanumeric())
        .min_by(|(_, p), (_, q)| dist(p).total_cmp(&dist(q)))?
        .0;
    let base = t.chars[best].bbox;
    let same_line = |c: &proofback_pdf::TextChar| {
        let mid = f32::midpoint(c.bbox[1], c.bbox[3]);
        mid > base[1] && mid < base[3]
    };
    let mut s = best;
    while s > 0 && best - s < NOTE_WINDOW && same_line(&t.chars[s - 1]) {
        s -= 1;
    }
    let mut e = best + 1;
    while e < t.chars.len() && e - best < NOTE_WINDOW && same_line(&t.chars[e]) {
        e += 1;
    }
    let text: String = t.chars[s..e].iter().map(|c| c.c).collect();
    Some(MarkedText {
        text,
        prefix: t.chars[s.saturating_sub(CONTEXT)..s]
            .iter()
            .map(|c| c.c)
            .collect(),
        suffix: t.chars[e..(e + CONTEXT).min(t.chars.len())]
            .iter()
            .map(|c| c.c)
            .collect(),
        start: best,
        end: s,
    })
}

fn anchor_caret(
    input: &Input<'_>,
    a: &PdfAnnotation,
    b: &PageBox,
    t: &PageText,
) -> Option<Anchored> {
    let cx = a.rect[0].midpoint(a.rect[2]);
    let cy = a.rect[1].midpoint(a.rect[3]);
    // Characters on the caret's line, then the boundary nearest to the caret.
    let line: Vec<usize> = (0..t.chars.len())
        .filter(|&i| {
            let c = &t.chars[i];
            !c.c.is_control() && c.bbox[1] - 3.0 <= a.rect[3] && c.bbox[3] + 3.0 >= a.rect[1]
        })
        .collect();
    let &boundary_char = line.iter().min_by(|&&p, &&q| {
        let dp = (t.chars[p].bbox[2] - cx).abs()
            + (t.chars[p].bbox[1].midpoint(t.chars[p].bbox[3]) - cy).abs();
        let dq = (t.chars[q].bbox[2] - cx).abs()
            + (t.chars[q].bbox[1].midpoint(t.chars[q].bbox[3]) - cy).abs();
        dp.total_cmp(&dq)
    })?;
    // Insert after `boundary_char` when the caret is to its right half.
    let c = &t.chars[boundary_char];
    let split = if cx >= c.bbox[0].midpoint(c.bbox[2]) {
        boundary_char + 1
    } else {
        boundary_char
    };
    let before: String = t.chars[split.saturating_sub(CONTEXT)..split]
        .iter()
        .map(|c| c.c)
        .collect();
    let after: String = t.chars[split..(split + CONTEXT).min(t.chars.len())]
        .iter()
        .map(|c| c.c)
        .collect();
    let fb = fold_str(clean(&before).chars());
    let fa = fold_str(clean(&after).chars());
    let fb_trim: Vec<char> = trim_spaces(&fb.chars);
    let fa_trim: Vec<char> = trim_spaces(&fa.chars);
    if fb_trim.len() < 3 {
        return None;
    }
    let query: Vec<char> = fb_trim
        .iter()
        .chain(std::iter::once(&' '))
        .chain(fa_trim.iter())
        .copied()
        .collect();
    let pts = vec![b.to_top_left(cx, cy)];
    let cands = candidates(input, a.page, &pts);
    if cands.is_empty() {
        return caret_text_only(
            input,
            &fb_trim,
            &fa_trim,
            format!("{}‸{}", before.trim(), after.trim()),
        );
    }
    let windows = windows_for(input, &cands);
    let mut hits: Vec<(String, usize, usize)> = Vec::new();
    let max_cost = max_cost_for(query.len());
    for (file, win) in &windows {
        let src = input.sources.get(file)?;
        let chars = &src.folded.chars[win.clone()];
        let al = align::align(&query, chars, max_cost);
        for h in al.best {
            // Insertion point: where the text before the caret ends inside the hit.
            let hit = &chars[h.start..h.end];
            let ins = if h.cost == 0 {
                Some(h.start + fb_trim.len())
            } else {
                let b = align::align(&fb_trim, hit, max_cost_for(fb_trim.len()));
                (b.best.len() == 1).then(|| h.start + b.best[0].end)
            };
            if let Some(ins) = ins {
                hits.push((file.clone(), win.start + ins, h.cost));
            }
        }
    }
    let marked = format!("{}‸{}", before.trim(), after.trim());
    if hits.len() != 1 {
        return None;
    }
    let (file, ins, _) = hits.remove(0);
    let src = input.sources.get(&file)?;
    let byte = src.source_range_for_folded(ins - 1..ins)?.end;
    Some(Anchored {
        target: Some(make_target(&file, src, byte..byte)),
        confidence: Confidence::Exact,
        reason: "insertion point: unique match of the text around the caret".into(),
        marked,
    })
}

/// Without SyncTeX: the insertion point after the longest unique text before the
/// caret, or before the longest unique text after it. Each side must be at least
/// [`LONG_MATCH_CHARS`] long and occur exactly once in the project; when both sides
/// are found they must agree.
fn caret_text_only(
    input: &Input<'_>,
    before: &[char],
    after: &[char],
    marked: String,
) -> Option<Anchored> {
    // The longest unique piece at the inner end of `side` (next to the caret).
    let unique_piece = |side: &[char], at_end: bool| -> Option<(String, Range<usize>)> {
        for len in (LONG_MATCH_CHARS..=side.len()).rev() {
            let piece: String = if at_end {
                side[side.len() - len..].iter().collect()
            } else {
                side[..len].iter().collect()
            };
            if piece.starts_with(' ') || piece.ends_with(' ') {
                continue;
            }
            let mut hits = input.sources.files().flat_map(|(f, s)| {
                s.find_folded(&piece)
                    .into_iter()
                    .map(move |r| (f.to_owned(), r))
            });
            match (hits.next(), hits.next()) {
                (Some(h), None) => return Some(h),
                // Shorter pieces of a repeated piece are repeated too.
                (Some(_), Some(_)) => return None,
                _ => {}
            }
        }
        None
    };
    let left = unique_piece(before, true).map(|(f, r)| (f, r.end));
    let right = unique_piece(after, false).map(|(f, r)| (f, r.start));
    let (file, ins, how) = match (left, right) {
        (Some(l), Some(r)) => {
            let src = input.sources.get(&l.0)?;
            // Agree when only spaces separate the two points in the folded source.
            let gap_ok =
                l.0 == r.0 && l.1 <= r.1 && src.folded.chars[l.1..r.1].iter().all(|c| *c == ' ');
            if !gap_ok {
                return None;
            }
            (l.0, l.1, "the text on both sides of the caret")
        }
        (Some(l), None) => (l.0, l.1, "the text before the caret"),
        (None, Some(r)) => {
            let src = input.sources.get(&r.0)?;
            // Insert before the space that precedes the text after the caret.
            let mut i = r.1;
            while i > 0 && src.folded.chars[i - 1] == ' ' {
                i -= 1;
            }
            (r.0, i, "the text after the caret")
        }
        (None, None) => return None,
    };
    let src = input.sources.get(&file)?;
    let byte = src.source_range_for_folded(ins - 1..ins)?.end;
    Some(Anchored {
        target: Some(make_target(&file, src, byte..byte)),
        confidence: Confidence::Exact,
        reason: format!("insertion point: unique and long match of {how} (without SyncTeX)"),
        marked,
    })
}

fn trim_spaces(v: &[char]) -> Vec<char> {
    let s = v.iter().position(|c| *c != ' ').unwrap_or(v.len());
    let e = v.iter().rposition(|c| *c != ' ').map_or(s, |e| e + 1);
    v[s..e].to_vec()
}

fn clean(s: &str) -> String {
    s.replace("-\r\n", "")
        .replace("-\n", "")
        .replace(['\r', '\n', '\u{2}'], " ")
}

/// Search windows (folded char ranges) around SyncTeX candidates, per file.
fn windows_for(input: &Input<'_>, cands: &[(String, u32, f32)]) -> Vec<(String, Range<usize>)> {
    let Some(top) = cands.first().map(|c| c.2) else {
        return Vec::new();
    };
    let mut per_file: BTreeMap<&str, (u32, u32, f32)> = BTreeMap::new();
    for (f, l, s) in cands {
        if *s < top * 0.15 {
            continue;
        }
        let e = per_file.entry(f.as_str()).or_insert((*l, *l, 0.0));
        e.0 = e.0.min(*l);
        e.1 = e.1.max(*l);
        e.2 += *s;
    }
    let mut files: Vec<(&str, (u32, u32, f32))> = per_file.into_iter().collect();
    files.sort_by(|a, b| b.1.2.total_cmp(&a.1.2));
    files
        .into_iter()
        .take(2)
        .filter_map(|(f, (lo, hi, _))| {
            let src = input.sources.get(f)?;
            let lo = (lo as usize).saturating_sub(4).max(1);
            let hi = (hi as usize + 4).min(src.line_count());
            let start = src.line_range(lo)?.start;
            let end = src.line_range(hi)?.end;
            let r = src.folded_range_for_source(start..end)?;
            Some((f.to_owned(), r))
        })
        .collect()
}

type Found = (String, Range<usize>, Confidence, String);

/// How far above the SyncTeX line a mark may be found: the length of a long caption.
const ARGUMENT_LINES: u32 = 40;

/// SyncTeX names the line that closes a long argument (a caption, a footnote), which can be
/// far below the marked text. Looks there for text that the windows do not hold.
fn align_before(input: &Input<'_>, m: &MarkedText, cands: &[(String, u32, f32)]) -> Option<Found> {
    let (file, line, _) = cands.first()?;
    let above = |found: &Found| {
        &found.0 == file
            && input.sources.get(file).is_some_and(|src| {
                let at = src.line_col(found.1.start).0;
                (line.saturating_sub(ARGUMENT_LINES)..=*line).contains(&at)
            })
    };
    align_text_only(input, m)
        .filter(above)
        .or_else(|| Near::find(input, m)?.align(input, m).filter(above))
}

fn max_cost_for(len: usize) -> usize {
    if len < 6 { 0 } else { (len * 12 / 100).max(1) }
}

fn align_in_windows(
    input: &Input<'_>,
    m: &MarkedText,
    cands: &[(String, u32, f32)],
) -> Option<Found> {
    let q = fold_str(m.text.chars());
    let query = trim_spaces(&q.chars);
    if query.is_empty() {
        return None;
    }
    let pre = trim_spaces(&fold_str(m.prefix.chars()).chars);
    let suf = trim_spaces(&fold_str(m.suffix.chars()).chars);
    let windows = windows_for(input, cands);
    let max_cost = max_cost_for(query.len());
    let mut all: Vec<(String, Range<usize>, usize)> = Vec::new();
    let mut second: Option<usize> = None;
    for (file, win) in &windows {
        let src = input.sources.get(file)?;
        let al = align::align(&query, &src.folded.chars[win.clone()], max_cost);
        second = match (second, al.second_cost) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        for h in al.best {
            all.push((file.clone(), win.start + h.start..win.start + h.end, h.cost));
        }
    }
    let min = all.iter().map(|h| h.2).min()?;
    all.retain(|h| h.2 == min);
    let top_line = cands.first().map(|c| (c.0.clone(), c.1));
    choose(input, all, min, second, &pre, &suf, top_line)
}

fn choose(
    input: &Input<'_>,
    mut hits: Vec<(String, Range<usize>, usize)>,
    cost: usize,
    second: Option<usize>,
    pre: &[char],
    suf: &[char],
    top_line: Option<(String, u32)>,
) -> Option<Found> {
    if hits.is_empty() {
        return None;
    }
    let fuzzy_ok = cost == 0 || second.is_none_or(|s| s > cost + 1);
    if hits.len() == 1 {
        let (f, r, _) = hits.remove(0);
        let src = input.sources.get(&f)?;
        let range = src.source_range_for_folded(r)?;
        let (conf, reason) = if fuzzy_ok {
            (
                Confidence::Exact,
                if cost == 0 {
                    "unique match of the marked text".to_owned()
                } else {
                    format!("unique close match ({cost} edits)")
                },
            )
        } else {
            (
                Confidence::Line,
                "close match with competing alternatives".to_owned(),
            )
        };
        return Some((f, range, conf, reason));
    }
    // Several equally good hits: use the PDF context to choose.
    let mut scored: Vec<(usize, String, Range<usize>)> = hits
        .into_iter()
        .map(|(f, r, _)| {
            let src = input.sources.get(&f).expect("hit files exist");
            (context_agreement(src, &r, pre, suf), f, r)
        })
        .collect();
    scored.sort_by_key(|s| std::cmp::Reverse(s.0));
    let (best_s, f, r) = scored[0].clone();
    let runner_up = scored[1].0;
    let src = input.sources.get(&f)?;
    if best_s >= runner_up + 3 && cost == 0 {
        let range = src.source_range_for_folded(r)?;
        return Some((
            f,
            range,
            Confidence::Exact,
            "unique match once the surrounding text is considered".into(),
        ));
    }
    // Still ambiguous: prefer the hit on the best SyncTeX line, but only claim the line.
    let pick = top_line
        .and_then(|(tf, tl)| {
            scored.iter().find(|(_, f2, r2)| {
                f2 == &tf
                    && input
                        .sources
                        .get(f2)
                        .and_then(|s| s.source_range_for_folded(r2.clone()))
                        .is_some_and(|br| {
                            let (l, _) = input.sources.get(f2).expect("exists").line_col(br.start);
                            l == tl
                        })
            })
        })
        .cloned()
        .unwrap_or_else(|| scored[0].clone());
    let src = input.sources.get(&pick.1)?;
    let range = src.source_range_for_folded(pick.2)?;
    Some((
        pick.1,
        range,
        Confidence::Line,
        format!(
            "{} equally good matches; kept the one SyncTeX points at",
            scored.len()
        ),
    ))
}

/// How many characters of the PDF context (`pre` before the marked text, `suf` after
/// it, both folded) agree with the source next to the folded hit `r`.
fn context_agreement(src: &SourceFile, r: &Range<usize>, pre: &[char], suf: &[char]) -> usize {
    let before = &src.folded.chars[..r.start];
    let after = &src.folded.chars[r.end..];
    let left = pre
        .iter()
        .rev()
        .zip(before.iter().rev().skip_while(|c| **c == ' '))
        .take_while(|(p, t)| p == t)
        .count();
    let right = suf
        .iter()
        .zip(after.iter().skip_while(|c| **c == ' '))
        .take_while(|(p, t)| p == t)
        .count();
    left + right
}

/// Whether a unique match without SyncTeX is "long": the marked text
/// plus the PDF context that agrees with the source right next to it reach
/// [`LONG_MATCH_CHARS`].
pub fn is_long_match(marked_chars: usize, agreeing_context: usize) -> bool {
    marked_chars + agreeing_context >= LONG_MATCH_CHARS
}

/// Length of the pieces of PDF text that [`Near`] looks up in the sources.
const PIECE: usize = LONG_MATCH_CHARS;
/// Pieces of one passage may lie this many source characters apart (commands, citations).
const PASSAGE: usize = 600;

/// Where the text around a mark is in the sources, without SyncTeX: for a mark that is too
/// short or repeated to find by itself, or that a citation or macro splits.
struct Near {
    file: String,
    /// The line of the piece closest to the mark.
    line: u32,
    /// The passage, as a folded range that also covers the mark.
    window: Range<usize>,
}

impl Near {
    /// Looks up pieces of the marked text and its PDF context that occur exactly once in the
    /// project. They must all lie in one passage of one file; otherwise there is no answer.
    fn find(input: &Input<'_>, m: &MarkedText) -> Option<Self> {
        let parts =
            [&m.prefix, &m.text, &m.suffix].map(|t| trim_spaces(&fold_str(t.chars()).chars));
        let (start, end) = (parts[0].len(), parts[0].len() + parts[1].len() + 2);
        let text: Vec<char> = parts.join(&' ');
        let mut closest: Option<(usize, String, usize)> = None;
        let mut hull: Option<Range<usize>> = None;
        for at in (0..(text.len() + 1).saturating_sub(PIECE)).step_by(4) {
            let piece: String = text[at..at + PIECE].iter().collect();
            let Some((file, hit)) = only_hit(input, piece.trim()) else {
                continue;
            };
            let distance = start.saturating_sub(at + PIECE) + at.saturating_sub(end);
            let h = hull.get_or_insert_with(|| hit.clone());
            *h = h.start.min(hit.start)..h.end.max(hit.end);
            if h.len() > PASSAGE || closest.as_ref().is_some_and(|c| c.1 != file) {
                return None;
            }
            if closest.as_ref().is_none_or(|c| distance < c.0) {
                closest = Some((distance, file, hit.start));
            }
        }
        let ((_, file, at), hull) = (closest?, hull?);
        let src = input.sources.get(&file)?;
        let margin = CONTEXT + parts[1].len();
        let line = src.source_range_for_folded(at..at + 1)?.start;
        Some(Self {
            line: src.line_col(line).0,
            window: hull.start.saturating_sub(margin)
                ..(hull.end + margin).min(src.folded.chars.len()),
            file,
        })
    }

    /// Finds the marked text inside the passage. Exact only when the match is long, counting
    /// the PDF context that agrees with the source right next to it.
    fn align(&self, input: &Input<'_>, m: &MarkedText) -> Option<Found> {
        let [pre, query, suf] =
            [&m.prefix, &m.text, &m.suffix].map(|t| trim_spaces(&fold_str(t.chars()).chars));
        if query.is_empty() {
            return None;
        }
        let src = input.sources.get(&self.file)?;
        let text = &src.folded.chars[self.window.clone()];
        let al = align::align(&query, text, max_cost_for(query.len()));
        let cost = al.best.first()?.cost;
        let hits: Vec<_> = al
            .best
            .into_iter()
            .map(|h| {
                let r = self.window.start + h.start..self.window.start + h.end;
                (self.file.clone(), r, h.cost)
            })
            .collect();
        let agree = hits
            .iter()
            .map(|(_, r, _)| context_agreement(src, r, &pre, &suf))
            .max()?;
        let top = Some((self.file.clone(), self.line));
        let mut found = choose(input, hits, cost, al.second_cost, &pre, &suf, top)?;
        if found.2 == Confidence::Exact && !is_long_match(query.len(), agree) {
            found.2 = Confidence::Line;
        }
        found.3 = match found.2 {
            Confidence::Exact => "match in the passage around it (without SyncTeX)".into(),
            _ => "short or repeated text in the passage around it (without SyncTeX)".into(),
        };
        Some(found)
    }
}

/// The one place `needle` occurs in the project, if there is exactly one.
fn only_hit(input: &Input<'_>, needle: &str) -> Option<(String, Range<usize>)> {
    let mut hits = input.sources.files().flat_map(|(f, src)| {
        src.find_folded(needle)
            .into_iter()
            .map(move |r| (f.to_owned(), r))
    });
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

fn align_text_only(input: &Input<'_>, m: &MarkedText) -> Option<Found> {
    let query: String = trim_spaces(&fold_str(m.text.chars()).chars)
        .into_iter()
        .collect();
    if query.chars().count() < 3 {
        return None;
    }
    let pre = trim_spaces(&fold_str(m.prefix.chars()).chars);
    let suf = trim_spaces(&fold_str(m.suffix.chars()).chars);
    let mut hits = Vec::new();
    for (f, src) in input.sources.files() {
        for r in src.find_folded(&query) {
            hits.push((f.to_owned(), r, 0));
        }
    }
    let n = hits.len();
    let qlen = query.chars().count();
    let agree = match hits.as_slice() {
        [(f, r, _)] => input
            .sources
            .get(f)
            .map_or(0, |src| context_agreement(src, r, &pre, &suf)),
        _ => 0,
    };
    let mut found = choose(input, hits, 0, None, &pre, &suf, None)?;
    // Without SyncTeX, short unique matches are only trusted to the line, unless the
    // text around them in the PDF agrees with the source and makes them long.
    if found.2 == Confidence::Exact && n == 1 && !is_long_match(qlen, agree) {
        found.2 = Confidence::Line;
        found.3 = "unique match, but short and found without SyncTeX".into();
    } else if found.2 == Confidence::Exact && n == 1 && qlen < LONG_MATCH_CHARS {
        found.3 = format!(
            "unique match; {agree} characters of the surrounding text agree (without SyncTeX)"
        );
    } else if found.2 == Confidence::Exact {
        found.3 = format!("{} (without SyncTeX)", found.3);
    }
    Some(found)
}

fn region_from_candidates(input: &Input<'_>, cands: &[(String, u32, f32)]) -> Option<Anchored> {
    for (f, line, _) in cands.iter().take(5) {
        let src = input.sources.get(f)?;
        let lr = src.line_range(*line as usize)?;
        if let Some(block) = src.normalized.blocks().iter().find(|b| {
            matches!(
                b.kind,
                BlockKind::Figure | BlockKind::Table | BlockKind::DisplayMath
            ) && b.source.start <= lr.start
                && lr.end <= b.source.end
        }) {
            let what = match block.kind {
                BlockKind::Figure => "figure",
                BlockKind::Table => "table",
                _ => "display maths",
            };
            return Some(Anchored {
                target: Some(make_target(f, src, block.source.clone())),
                confidence: Confidence::Region,
                reason: format!("annotation is on a {what}"),
                marked: String::new(),
            });
        }
    }
    None
}

fn fallback(
    input: &Input<'_>,
    cands: &[(String, u32, f32)],
    marked: String,
    why: &str,
) -> Anchored {
    if let Some((f, line, _)) = cands.first()
        && let Some(src) = input.sources.get(f)
        && let Some(r) = src.line_range(*line as usize)
    {
        return Anchored {
            target: Some(make_target(f, src, trim_range(&src.text, r))),
            confidence: Confidence::Line,
            reason: format!("{why}; SyncTeX line"),
            marked,
        };
    }
    Anchored {
        target: None,
        confidence: Confidence::Page,
        reason: format!("{why}; needs a human"),
        marked,
    }
}

fn trim_range(text: &str, r: Range<usize>) -> Range<usize> {
    let s = &text[r.clone()];
    let lead = s.len() - s.trim_start().len();
    let trail = s.len() - s.trim_end().len();
    if lead + trail >= s.len() {
        return r;
    }
    r.start + lead..r.end - trail
}

fn line_range_of(src: &SourceFile, offset: usize) -> Range<usize> {
    let (line, _) = src.line_col(offset);
    src.line_range(line as usize)
        .map_or(offset..offset, |r| trim_range(&src.text, r))
}

/// Build a [`Target`] with line/column positions and quote context.
pub fn make_target(file: &str, src: &SourceFile, range: Range<usize>) -> Target {
    let (line, column) = src.line_col(range.start);
    let (end_line, end_column) = src.line_col(range.end);
    let text = &src.text;
    let prefix_start = floor_char(text, range.start.saturating_sub(QUOTE_CONTEXT * 2));
    let prefix: String = text[prefix_start..range.start]
        .chars()
        .rev()
        .take(QUOTE_CONTEXT)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let suffix_end = ceil_char(text, (range.end + QUOTE_CONTEXT * 4).min(text.len()));
    let suffix: String = text[range.end..suffix_end]
        .chars()
        .take(QUOTE_CONTEXT)
        .collect();
    Target {
        file: file.to_owned(),
        range: ByteRange {
            start: range.start,
            end: range.end,
        },
        line,
        column,
        end_line,
        end_column,
        quote: Quote {
            exact: text[range].to_owned(),
            prefix,
            suffix,
        },
    }
}

fn floor_char(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_char(s: &str, mut i: usize) -> usize {
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// Build a [`Suggestion`] if any (re-exported for other crates).
pub fn suggestion_for(kind: Kind, contents: &str) -> Option<Suggestion> {
    classify::suggestion(kind, contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(sources: &'a Sources, texts: &'a HashMap<u32, PageText>) -> Input<'a> {
        Input {
            round: "t",
            annotations: &[],
            boxes: &[],
            texts,
            synctex: None,
            project_root: Path::new("."),
            sources,
            anonymize: false,
        }
    }

    fn marked(prefix: &str, text: &str, suffix: &str) -> MarkedText {
        MarkedText {
            text: text.into(),
            prefix: prefix.into(),
            suffix: suffix.into(),
            start: 0,
            end: 0,
        }
    }

    #[test]
    fn the_passage_around_a_mark_finds_short_and_split_marks() {
        let body = "It is robust to noise in every sensor we tried \\citep{lee} and to drift.\n\
                    Other parts are robust to noise as well.\n";
        let sources = Sources::new(vec![
            ("a.tex".into(), body.into()),
            (
                "b.tex".into(),
                "A copied sentence about gradient clipping.\n".into(),
            ),
            (
                "c.tex".into(),
                "A copied sentence about gradient clipping.\n".into(),
            ),
        ]);
        let texts = HashMap::new();
        let inp = input(&sources, &texts);
        let find = |m: MarkedText| Near::find(&inp, &m).and_then(|near| near.align(&inp, &m));

        // Two characters, all over the project: the context places it.
        let (file, range, confidence, _) =
            find(marked("robust to noise ", "in", " every sensor we tried")).unwrap();
        assert_eq!((file.as_str(), &body[range.clone()]), ("a.tex", "in"));
        assert_eq!(range.start, body.find("in every").unwrap());
        assert_eq!(confidence, Confidence::Exact);
        // The passage occurs twice, or nowhere: no answer.
        assert!(find(marked("A copied sentence ", "about", " gradient clipping")).is_none());
        assert!(
            find(marked(
                "In Proceedings of the ",
                "2019",
                " conference on vision"
            ))
            .is_none()
        );
        // Pieces of the context from different files: no answer.
        let sources = Sources::new(vec![
            (
                "a.tex".into(),
                "the first unique passage of the paper\n".into(),
            ),
            (
                "b.tex".into(),
                "another unique passage in the appendix\n".into(),
            ),
        ]);
        let inp = input(&sources, &texts);
        let m = marked(
            "the first unique passage of ",
            "it",
            " unique passage in the appendix",
        );
        assert!(Near::find(&inp, &m).is_none());
    }

    #[test]
    fn long_match_boundary() {
        assert!(!is_long_match(LONG_MATCH_CHARS - 1, 0));
        assert!(is_long_match(LONG_MATCH_CHARS, 0));
        assert!(!is_long_match(5, LONG_MATCH_CHARS - 6));
        assert!(is_long_match(5, LONG_MATCH_CHARS - 5));
    }

    #[test]
    fn text_only_needs_a_unique_long_match_for_exact() {
        // 19 and 20 folded characters, each unique in the project.
        let short = "quartz falcon ember"; // 19
        let long = "quartz falcon embers"; // 20
        assert_eq!(short.chars().count(), LONG_MATCH_CHARS - 1);
        assert_eq!(long.chars().count(), LONG_MATCH_CHARS);
        let src = format!("Intro line.\nThe {long} glow tonight.\nOther text here.\n");
        let sources = Sources::new(vec![("a.tex".into(), src)]);
        let texts = HashMap::new();
        let inp = input(&sources, &texts);

        // Short, no agreeing context: line.
        let f = align_text_only(&inp, &marked("zzz ", short, "")).unwrap();
        assert_eq!(f.2, Confidence::Line, "{}", f.3);
        // Long on its own: exact.
        let f = align_text_only(&inp, &marked("", long, "")).unwrap();
        assert_eq!(f.2, Confidence::Exact, "{}", f.3);
        // Short, but the context in the PDF agrees with the source: long enough.
        let f = align_text_only(&inp, &marked("The quartz ", "falcon embers", " glow")).unwrap();
        assert_eq!(f.2, Confidence::Exact, "{}", f.3);
        // Short with one character of context too few: line.
        let ctx = LONG_MATCH_CHARS - "falcon embers".chars().count() - 1;
        let pre: String = "The quartz "
            .chars()
            .rev()
            .take(ctx)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let f = align_text_only(&inp, &marked(&pre, "falcon embers", "")).unwrap();
        assert_eq!(f.2, Confidence::Line, "{} ({pre:?})", f.3);
    }

    #[test]
    fn repeated_text_is_never_exact_without_context() {
        let src = "alpha beta gamma delta epsilon zeta\nalpha beta gamma delta epsilon zeta\n";
        let sources = Sources::new(vec![("a.tex".into(), src.into())]);
        let texts = HashMap::new();
        let f = align_text_only(
            &input(&sources, &texts),
            &marked("", "beta gamma delta epsilon", ""),
        )
        .unwrap();
        assert_eq!(f.2, Confidence::Line, "{}", f.3);
    }

    #[test]
    fn caret_without_synctex_uses_long_unique_text() {
        let src =
            "First we measured the drift of every station carefully and then\nwe removed it.\n";
        let sources = Sources::new(vec![("a.tex".into(), src.into())]);
        let texts = HashMap::new();
        let inp = input(&sources, &texts);
        let chars = |s: &str| fold_str(s.chars()).chars;
        // Both sides unique and long: the point between "station" and "carefully".
        let r = caret_text_only(
            &inp,
            &chars("measured the drift of every station"),
            &chars("carefully and then we"),
            String::new(),
        )
        .unwrap();
        let t = r.target.unwrap();
        assert_eq!(
            &src[..t.range.start],
            "First we measured the drift of every station"
        );
        assert_eq!(r.confidence, Confidence::Exact);
        // Only short text on both sides: nothing.
        assert!(
            caret_text_only(&inp, &chars("station"), &chars("carefully"), String::new()).is_none()
        );
        // Sides that do not meet: nothing.
        assert!(
            caret_text_only(
                &inp,
                &chars("measured the drift of every"),
                &chars("carefully and then we"),
                String::new()
            )
            .is_none()
        );
    }

    #[test]
    fn a_mark_far_above_its_synctex_line_is_found() {
        let body = "\\caption{Curves for our method with synthetic feedback.\n\nMore.\n\n\n\n\n\n\nThe end.}\n";
        let sources = Sources::new(vec![("a.tex".into(), body.into())]);
        let texts = HashMap::new();
        let inp = input(&sources, &texts);
        let m = marked("Curves for ", "our method with synthetic feedback", ".");
        let at = |line| {
            let cands = [("a.tex".to_owned(), line, 1.0)];
            align_in_windows(&inp, &m, &cands).or_else(|| align_before(&inp, &m, &cands))
        };
        let (_, range, _, _) = at(10).unwrap();
        assert_eq!(&body[range], "our method with synthetic feedback");
        // Text below the SyncTeX line is not inside an argument that closes there.
        let cands = [("a.tex".to_owned(), 0, 1.0)];
        assert!(align_before(&inp, &m, &cands).is_none());
    }

    #[test]
    fn anchoring_looks_above_the_synctex_line_of_a_long_argument() {
        let body = "\\caption{Curves for our method with synthetic feedback.\n\nMore.\n\n\n\n\n\n\nThe end.}\n";
        let sources = Sources::new(vec![("a.tex".into(), body.into())]);
        let texts = HashMap::new();
        // One box at (72bp, 72bp), recorded for line 10: the line that closes the caption.
        let data = "SyncTeX Version:1\nInput:1:./a.tex\nUnit:1\nContent:\n{1\n\
                    (1,10:4736286,4736286:6578176,657818,0\n)\n}1\nPostamble:\n";
        let st = SyncTex::parse(data.as_bytes(), proofback_synctex::Limits::default()).unwrap();
        let mut inp = input(&sources, &texts);
        inp.synctex = Some(&st);
        let points = [(80.0, 68.0)];
        assert_eq!(candidates(&inp, 1, &points)[0].1, 10);
        let m = marked("Curves for ", "our method with synthetic feedback", ".");
        let found = anchor_marked(&inp, 1, Some(m), &points, false, Kind::Highlight);
        assert!(found.target.is_some());
        assert_eq!(found.confidence, Confidence::Exact);
    }
}
