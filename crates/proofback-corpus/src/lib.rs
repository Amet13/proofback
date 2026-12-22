//! Synthetic accuracy corpus.
//!
//! [`generate`] places annotations of every type on text whose source location is
//! known, writing them the way different PDF apps do (quad order, missing notes,
//! padding). [`evaluate`] runs the real import on the annotated PDF and compares
//! every item with the ground truth.
//!
//! Ground truth is only taken from spans that occur exactly once in both the PDF
//! text and the normalised source, so it is unambiguous.

pub mod real;

/// PDFium for tests, or `None` (with a note on stderr) when it is missing, unless
/// `PROOFBACK_REQUIRE_PDFIUM` is set, in which case a missing PDFium fails the test.
pub fn test_pdfium() -> Option<pdfium_render::prelude::Pdfium> {
    match proofback_pdf::load_pdfium(None) {
        Ok(p) => Some(p),
        Err(e) if std::env::var_os("PROOFBACK_REQUIRE_PDFIUM").is_none() => {
            eprintln!("skipping: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use proofback_anchor::{Input, Sources, import};
use proofback_model::{Confidence, Item, Origin};
use proofback_pdf::{AnnotationSpec, Limits, PageText, TextExtractor, extract, write_annotations};
use proofback_synctex::SyncTex;
use proofback_tex::fold_str;
use serde::{Deserialize, Serialize};

/// A fixture project: sources, SyncTeX and the compiled PDF.
#[derive(Debug)]
pub struct Fixture {
    pub name: String,
    pub root: PathBuf,
    pub sources: Sources,
    pub synctex: SyncTex,
    pub pdf: Vec<u8>,
}

impl Fixture {
    pub fn load(root: &Path) -> std::io::Result<Self> {
        let mut files = Vec::new();
        collect_tex(root, root, &mut files)?;
        let synctex = SyncTex::open(
            root.join("main.synctex.gz"),
            proofback_synctex::Limits::default(),
        )
        .map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(Self {
            name: root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            root: root.to_path_buf(),
            sources: {
                let (bibliography, files): (Vec<_>, Vec<_>) = files
                    .into_iter()
                    .partition(|(name, _)| is(name, "bib") || is(name, "bbl"));
                let bbl_only = !bibliography.iter().any(|(name, _)| is(name, "bib"));
                Sources::new(files).with_bibliography(
                    bibliography
                        .into_iter()
                        .filter(|(name, _)| bbl_only || is(name, "bib")),
                )
            },
            synctex,
            pdf: std::fs::read(root.join("main.pdf"))?,
        })
    }
}

fn is(name: &str, extension: &str) -> bool {
    Path::new(name).extension().is_some_and(|x| x == extension)
}

fn collect_tex(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::path);
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            collect_tex(root, &p, out)?;
        } else if p
            .extension()
            .is_some_and(|x| x == "tex" || x == "bib" || x == "bbl")
        {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, std::fs::read_to_string(&p)?));
        }
    }
    Ok(())
}

/// The annotation types the corpus exercises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Case {
    Highlight,
    HighlightNote,
    Delete,
    Replace,
    Question,
    Squiggly,
    Insert,
    StickyNote,
    /// A handwritten mark (`/Ink`); see [`generate_ink`]. Not part of [`Case::ALL`]:
    /// the ink set is scored on its own.
    Ink,
}

impl Case {
    pub const ALL: [Case; 8] = [
        Case::Highlight,
        Case::HighlightNote,
        Case::Delete,
        Case::Replace,
        Case::Question,
        Case::Squiggly,
        Case::Insert,
        Case::StickyNote,
    ];

    /// Cases whose correct answer is an exact character range or insertion point.
    pub fn expects_exact(self) -> bool {
        !matches!(self, Case::StickyNote | Case::Ink)
    }
}

/// Ground truth for one generated annotation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Truth {
    pub nm: String,
    pub case: Case,
    pub file: String,
    /// Expected byte range (empty for insertion points).
    pub range: Range<usize>,
    /// Lines that count as correct for line-level answers.
    pub lines: Range<u32>,
}

/// Tiny deterministic generator (xorshift64*).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
}

struct PageIndex {
    text: PageText,
    folded: String,
}

/// Generate up to `count` annotations on a fixture. Returns the annotated PDF and
/// the ground truth.
pub fn generate(
    fx: &Fixture,
    pdfium: &pdfium_render::prelude::Pdfium,
    count: usize,
    seed: u64,
) -> Result<(Vec<u8>, Vec<Truth>), String> {
    let ex = TextExtractor::open(pdfium, &fx.pdf).map_err(|e| e.to_string())?;
    let pages: Vec<PageIndex> = (1..=ex.page_count())
        .map(|p| {
            let text = ex.page(p).map_err(|e| e.to_string())?;
            let f = fold_str(text.chars.iter().map(|c| c.c));
            Ok(PageIndex {
                folded: f.chars.iter().collect(),
                text,
            })
        })
        .collect::<Result<_, String>>()?;
    let all_pdf: String = pages
        .iter()
        .map(|p| p.folded.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    let mut rng = Rng::new(seed);
    let mut specs = Vec::new();
    let mut truths = Vec::new();
    let mut used: Vec<(u32, Range<usize>)> = Vec::new();
    let mut attempts = 0;
    while truths.len() < count && attempts < count * 200 {
        attempts += 1;
        let case = Case::ALL[truths.len() % Case::ALL.len()];
        let pi = rng.below(pages.len());
        let page = &pages[pi];
        let page_no = pi as u32 + 1;
        let chars = &page.text.chars;
        if chars.len() < 50 {
            continue;
        }
        // A span of 1-4 whole words, possibly across a line break for long spans.
        let start = rng.below(chars.len() - 1);
        if !chars[start].c.is_alphabetic() || (start > 0 && chars[start - 1].c.is_alphanumeric()) {
            continue;
        }
        let words = 1 + rng.below(4);
        let mut end = start;
        let mut seen = 0;
        while end < chars.len() {
            if !chars[end].c.is_alphanumeric() {
                if chars[end].c == ' ' || chars[end].c == '\r' || chars[end].c == '\n' {
                    seen += 1;
                    if seen == words {
                        break;
                    }
                } else {
                    break;
                }
            }
            end += 1;
        }
        let span: String = chars[start..end].iter().map(|c| c.c).collect();
        if span.contains(['\u{2}', '-', '\u{FFFE}'])
            || span.chars().filter(|c| c.is_alphabetic()).count() < 4
        {
            continue;
        }
        if used
            .iter()
            .any(|(p, r)| *p == page_no && r.start < end + 2 && start < r.end + 2)
        {
            continue;
        }
        let folded: String = trim(&fold_str(span.chars()).chars.iter().collect::<String>());
        if folded.chars().count() < 5 || all_pdf.matches(&folded).count() != 1 {
            continue;
        }
        let mut found = Vec::new();
        for (f, src) in fx.sources.files() {
            for r in src.find_folded(&folded) {
                found.push((f.to_owned(), r));
            }
        }
        if found.len() != 1 {
            continue;
        }
        let (file, fr) = found.remove(0);
        let src = fx.sources.get(&file).expect("file exists");
        let Some(range) = src.source_range_for_folded(fr) else {
            continue;
        };
        let (l0, _) = src.line_col(range.start);
        let (l1, _) = src.line_col(range.end);
        let quads = quads_for(&chars[start..end], truths.len() % 3);
        let nm = format!("t{}", truths.len());
        let bbox = union(&quads);
        let mut spec = AnnotationSpec::new(page_no, "Highlight", bbox);
        spec.nm = Some(nm.clone());
        spec.author = Some(["Prof. Hale", "Dr. Okafor"][truths.len() % 2].into());
        let mut truth_range = range.clone();
        match case {
            Case::Highlight => spec.quads = quads,
            Case::HighlightNote => {
                spec.quads = quads;
                spec.contents = Some("Please clarify this part.".into());
            }
            Case::Delete => {
                spec.subtype = "StrikeOut".into();
                spec.quads = quads;
            }
            Case::Replace => {
                spec.subtype = "StrikeOut".into();
                spec.quads = quads;
                spec.contents = Some("Replace with “sharper wording”".into());
            }
            Case::Question => {
                spec.subtype = "Underline".into();
                spec.quads = quads;
                spec.contents = Some("Is this really true?".into());
            }
            Case::Squiggly => {
                spec.subtype = "Squiggly".into();
                spec.quads = quads;
                // Some apps omit /Contents entirely.
            }
            Case::Insert => {
                let last = chars[end - 1];
                let x = last.bbox[2];
                spec.subtype = "Caret".into();
                spec.rect = [x - 3.0, last.bbox[1] - 2.0, x + 3.0, last.bbox[1] + 4.0];
                spec.contents = Some("and its variants".into());
                truth_range = range.end..range.end;
            }
            Case::Ink => unreachable!("ink marks come from generate_ink"),
            Case::StickyNote => {
                let last = chars[end - 1];
                spec.subtype = "Text".into();
                // Viewers put the icon's top-left corner where the reviewer clicked.
                let mid = f32::midpoint(last.bbox[1], last.bbox[3]) + 2.0;
                spec.rect = [last.bbox[2] + 2.0, mid - 18.0, last.bbox[2] + 20.0, mid];
                spec.contents = Some("Why is this needed?".into());
                spec.names.push(("Name".into(), "Comment".into()));
            }
        }
        used.push((page_no, start..end));
        specs.push(spec);
        truths.push(Truth {
            nm,
            case,
            file,
            range: truth_range,
            lines: l0..l1 + 1,
        });
    }
    let pdf = write_annotations(&fx.pdf, &specs).map_err(|e| e.to_string())?;
    Ok((pdf, truths))
}

/// How a tablet application writes a handwritten mark. The applications named below
/// are the ones each shape is modelled on; the shapes have not yet been checked
/// against files those applications saved. The real-world set (`fixtures/real/`) is
/// where that happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InkForm {
    /// One `/Ink` annotation per stroke, each with a tight `/Rect`: a loop around the
    /// words and an underline, written separately. Modelled on Apple Markup (iPadOS,
    /// macOS Preview), which ends an annotation when the pen lifts.
    StrokePerAnnotation,
    /// One `/Ink` annotation holding every stroke of the mark in `/InkList`, with a
    /// `/Rect` padded by the pen width. Modelled on Adobe Acrobat's Draw tool and
    /// Xodo, which group the strokes drawn in one go.
    StrokesInOne,
    /// One stroke in the right margin beside the line, as a reviewer marks a line
    /// with a vertical bar (either application).
    MarginBar,
}

impl InkForm {
    pub const ALL: [InkForm; 3] = [
        InkForm::StrokePerAnnotation,
        InkForm::StrokesInOne,
        InkForm::MarginBar,
    ];
}

/// A closed loop of `n` points around a box.
fn ink_loop([x0, y0, x1, y1]: [f32; 4], pad: f32, n: usize) -> Vec<[f32; 2]> {
    let (cx, cy) = (f32::midpoint(x0, x1), f32::midpoint(y0, y1));
    let (rx, ry) = ((x1 - x0) / 2.0 + pad, (y1 - y0) / 2.0 + pad);
    (0..=n)
        .map(|i| {
            let t = std::f32::consts::TAU * i as f32 / n as f32;
            [cx + rx * t.cos(), cy + ry * t.sin()]
        })
        .collect()
}

/// Widen `start..end` to the run of text on its line: neighbours on the same line
/// closer than 12 pt (a word space, never a column gap).
fn text_run(chars: &[proofback_pdf::TextChar], start: usize, end: usize) -> (usize, usize) {
    let y = f32::midpoint(chars[start].bbox[1], chars[start].bbox[3]);
    let same = |c: &proofback_pdf::TextChar| {
        c.c.is_whitespace() || (f32::midpoint(c.bbox[1], c.bbox[3]) - y).abs() <= 3.0
    };
    let near = |a: &proofback_pdf::TextChar, b: &proofback_pdf::TextChar| {
        a.c.is_whitespace() || b.c.is_whitespace() || (b.bbox[0] - a.bbox[2]).abs() < 12.0
    };
    let (mut s, mut e) = (start, end);
    while s > 0 && chars[s - 1].c != '\n' && same(&chars[s - 1]) && near(&chars[s - 1], &chars[s]) {
        s -= 1;
    }
    while e < chars.len()
        && chars[e].c != '\n'
        && chars[e].c != '\r'
        && same(&chars[e])
        && near(&chars[e - 1], &chars[e])
    {
        e += 1;
    }
    while s < e && chars[s].c.is_whitespace() {
        s += 1;
    }
    while e > s && chars[e - 1].c.is_whitespace() {
        e -= 1;
    }
    (s, e)
}

/// Whether the letters of `span` sit on one text line.
fn one_line(span: &[proofback_pdf::TextChar]) -> bool {
    let ys: Vec<f32> = span
        .iter()
        .filter(|c| c.c.is_alphanumeric())
        .map(|c| f32::midpoint(c.bbox[1], c.bbox[3]))
        .collect();
    ys.iter().all(|y| (y - ys[0]).abs() <= 3.0)
}

fn stroke_rect(strokes: &[Vec<[f32; 2]>], pad: f32) -> [f32; 4] {
    let mut r = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for [x, y] in strokes.iter().flatten() {
        r = [r[0].min(*x), r[1].min(*y), r[2].max(*x), r[3].max(*y)];
    }
    [r[0] - pad, r[1] - pad, r[2] + pad, r[3] + pad]
}

/// Generate up to `count` handwritten marks (cycling through [`InkForm::ALL`]) on
/// one-line spans whose source location is known. Truth is the span's line; ink is
/// never expected to be exact.
pub fn generate_ink(
    fx: &Fixture,
    pdfium: &pdfium_render::prelude::Pdfium,
    count: usize,
    seed: u64,
) -> Result<(Vec<u8>, Vec<Truth>), String> {
    let ex = TextExtractor::open(pdfium, &fx.pdf).map_err(|e| e.to_string())?;
    let pages: Vec<PageText> = (1..=ex.page_count())
        .map(|p| ex.page(p).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let mut rng = Rng::new(seed);
    let mut specs = Vec::new();
    let mut truths = Vec::new();
    let mut used: Vec<(u32, [f32; 4])> = Vec::new();
    let mut attempts = 0;
    while truths.len() < count && attempts < count * 400 {
        attempts += 1;
        let form = InkForm::ALL[truths.len() % InkForm::ALL.len()];
        let pi = rng.below(pages.len());
        let chars = &pages[pi].chars;
        let page_no = pi as u32 + 1;
        if chars.len() < 50 {
            continue;
        }
        let start = rng.below(chars.len() - 1);
        if !chars[start].c.is_alphabetic() || (start > 0 && chars[start - 1].c.is_alphanumeric()) {
            continue;
        }
        // 2-4 words on one text line.
        let words = 2 + rng.below(3);
        let (mut end, mut seen) = (start, 0);
        while end < chars.len() && chars[end].c != '\n' && chars[end].c != '\r' {
            if chars[end].c == ' ' {
                seen += 1;
                if seen == words {
                    break;
                }
            } else if !chars[end].c.is_alphanumeric() {
                break;
            }
            end += 1;
        }
        // A margin bar refers to the whole text line beside it (the run of text on
        // that line nearest to the bar, never the other column).
        let (start, end) = if form == InkForm::MarginBar {
            text_run(chars, start, end)
        } else {
            (start, end)
        };
        let span = &chars[start..end];
        let text: String = span.iter().map(|c| c.c).collect();
        if span.iter().filter(|c| c.c.is_alphabetic()).count() < 8
            || text.contains(['\u{2}', '-', '\u{FFFE}'])
            || !one_line(span)
        {
            continue;
        }
        let folded: String = trim(&fold_str(text.chars()).chars.iter().collect::<String>());
        let mut found = Vec::new();
        for (f, src) in fx.sources.files() {
            for r in src.find_folded(&folded) {
                found.push((f.to_owned(), r));
            }
        }
        if found.len() != 1 {
            continue;
        }
        let (file, fr) = found.remove(0);
        let src = fx.sources.get(&file).expect("file exists");
        let Some(range) = src.source_range_for_folded(fr) else {
            continue;
        };
        let (l0, _) = src.line_col(range.start);
        let (l1, _) = src.line_col(range.end);
        let bbox = span.iter().filter(|c| !c.c.is_whitespace()).fold(
            [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ],
            |r, c| {
                [
                    r[0].min(c.bbox[0]),
                    r[1].min(c.bbox[1]),
                    r[2].max(c.bbox[2]),
                    r[3].max(c.bbox[3]),
                ]
            },
        );
        let mark_box = match form {
            InkForm::MarginBar => [bbox[2] + 6.0, bbox[1], bbox[2] + 9.0, bbox[3]],
            _ => [bbox[0] - 4.0, bbox[1] - 5.0, bbox[2] + 4.0, bbox[3] + 4.0],
        };
        if used.iter().any(|(p, r)| {
            *p == page_no
                && r[0] < mark_box[2] + 30.0
                && mark_box[0] < r[2] + 30.0
                && r[1] < mark_box[3] + 30.0
                && mark_box[1] < r[3] + 30.0
        }) {
            continue;
        }
        used.push((page_no, mark_box));
        let nm = format!("ink{}", truths.len());
        let author = Some(["Prof. Hale", "Dr. Okafor"][truths.len() % 2].to_owned());
        let lp = ink_loop(bbox, 3.0, 24);
        let underline = vec![[bbox[0], bbox[1] - 3.0], [bbox[2], bbox[1] - 3.5]];
        match form {
            InkForm::StrokePerAnnotation => {
                for (k, stroke) in [lp, underline].into_iter().enumerate() {
                    let strokes = vec![stroke];
                    let mut s = AnnotationSpec::new(page_no, "Ink", stroke_rect(&strokes, 1.0));
                    s.nm = Some(if k == 0 {
                        nm.clone()
                    } else {
                        format!("{nm}-{k}")
                    });
                    s.author.clone_from(&author);
                    s.ink = strokes;
                    specs.push(s);
                }
            }
            InkForm::StrokesInOne => {
                let strokes = vec![lp, underline];
                let mut s = AnnotationSpec::new(page_no, "Ink", stroke_rect(&strokes, 5.0));
                s.nm = Some(nm.clone());
                s.author = author;
                s.ink = strokes;
                specs.push(s);
            }
            InkForm::MarginBar => {
                let x = f32::midpoint(mark_box[0], mark_box[2]);
                let strokes = vec![vec![[x, mark_box[1]], [x + 0.5, mark_box[3]]]];
                let mut s = AnnotationSpec::new(page_no, "Ink", stroke_rect(&strokes, 1.0));
                s.nm = Some(nm.clone());
                s.author = author;
                s.ink = strokes;
                specs.push(s);
            }
        }
        truths.push(Truth {
            nm,
            case: Case::Ink,
            file,
            range,
            lines: l0..l1 + 1,
        });
    }
    let pdf = write_annotations(&fx.pdf, &specs).map_err(|e| e.to_string())?;
    Ok((pdf, truths))
}

fn trim(s: &str) -> String {
    s.trim().to_owned()
}

/// One quad per text line, in one of several point orders apps use.
fn quads_for(chars: &[proofback_pdf::TextChar], variant: usize) -> Vec<[f32; 8]> {
    let mut lines: Vec<[f32; 4]> = Vec::new();
    for c in chars.iter().filter(|c| !c.c.is_whitespace()) {
        match lines.last_mut() {
            Some(l) if c.bbox[1] < l[3] && c.bbox[3] > l[1] => {
                l[0] = l[0].min(c.bbox[0]);
                l[1] = l[1].min(c.bbox[1]);
                l[2] = l[2].max(c.bbox[2]);
                l[3] = l[3].max(c.bbox[3]);
            }
            _ => lines.push(c.bbox),
        }
    }
    let pad = if variant == 2 { 1.0 } else { 0.0 };
    lines
        .into_iter()
        .map(|[x0, y0, x1, y1]| {
            let (x0, y0, x1, y1) = (x0 - pad, y0 - pad, x1 + pad, y1 + pad);
            match variant {
                1 => [x0, y0, x1, y0, x1, y1, x0, y1],
                _ => [x0, y1, x1, y1, x0, y0, x1, y0],
            }
        })
        .collect()
}

fn union(quads: &[[f32; 8]]) -> [f32; 4] {
    let mut r = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for q in quads {
        for k in 0..4 {
            r[0] = r[0].min(q[2 * k]);
            r[1] = r[1].min(q[2 * k + 1]);
            r[2] = r[2].max(q[2 * k]);
            r[3] = r[3].max(q[2 * k + 1]);
        }
    }
    r
}

/// Counts for one evaluation run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Metrics {
    pub total: usize,
    /// Items whose case expects an exact answer.
    pub exact_expected: usize,
    pub exact_correct: usize,
    pub line_correct: usize,
    /// Confident answers (exact or line) that were wrong.
    pub wrong: usize,
    pub page_only: usize,
    pub missing: usize,
    pub by_case: HashMap<String, CaseMetrics>,
    /// Why items that should be exact are not, by [`Miss`] label.
    #[serde(default)]
    pub misses: std::collections::BTreeMap<String, usize>,
}

/// Why an item whose case expects an exact range did not get one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Miss {
    /// The proposed match is in another file than the truth.
    DifferentFile,
    /// The marked text occurs more than once in the project.
    RepeatedText,
    /// The marked source range contains mathematics.
    Mathematics,
    /// The marked source range contains a macro (`\emph`, `\cite`, `\ref`, …).
    Macro,
    /// Hyphenation, a ligature or other characters differ between PDF and source.
    HyphenationOrLigature,
    /// Unique, but shorter than the length that counts as "long", so
    /// capped at `line`. A split of "other".
    ShortUnique,
    /// None of the above.
    Other,
}

impl Miss {
    pub fn label(self) -> &'static str {
        match self {
            Miss::DifferentFile => "match in a different file",
            Miss::RepeatedText => "repeated text in the project",
            Miss::Mathematics => "mathematics",
            Miss::Macro => "text produced by a macro",
            Miss::HyphenationOrLigature => "hyphenation or ligature difference",
            Miss::ShortUnique => "unique but short (other)",
            Miss::Other => "other",
        }
    }
}

/// Classify a miss: the first cause that applies, in the order of [`Miss`].
pub fn classify_miss(fx: &Fixture, t: &Truth, item: Option<&Item>, marked: &str) -> Miss {
    if let Some(tg) = item.and_then(|i| i.target.as_ref())
        && tg.file != t.file
    {
        return Miss::DifferentFile;
    }
    let src = fx.sources.get(&t.file).expect("truth file exists");
    let folded: String = fold_str(marked.chars()).chars.iter().collect();
    let folded = folded.trim();
    let occurrences: usize = if folded.is_empty() {
        0
    } else {
        fx.sources
            .files()
            .map(|(_, s)| s.find_folded(folded).len())
            .sum()
    };
    if occurrences > 1 {
        return Miss::RepeatedText;
    }
    let raw = src.text.get(t.range.clone()).unwrap_or_default();
    if raw.contains('$') || raw.contains("\\(") || raw.contains("\\[") {
        return Miss::Mathematics;
    }
    if raw.contains('\\') || raw.contains('~') {
        return Miss::Macro;
    }
    if occurrences == 0 {
        return Miss::HyphenationOrLigature;
    }
    if folded.chars().count() < proofback_anchor::LONG_MATCH_CHARS {
        return Miss::ShortUnique;
    }
    Miss::Other
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CaseMetrics {
    pub total: usize,
    pub exact: usize,
    pub line: usize,
    pub wrong: usize,
    pub page: usize,
}

impl Metrics {
    pub fn exact_recall(&self) -> f64 {
        ratio(self.exact_correct, self.exact_expected)
    }

    pub fn line_rate(&self) -> f64 {
        ratio(self.line_correct, self.total)
    }

    pub fn wrong_rate(&self) -> f64 {
        ratio(self.wrong, self.total)
    }

    pub fn page_rate(&self) -> f64 {
        ratio(self.page_only + self.missing, self.total)
    }

    pub fn merge(&mut self, o: &Metrics) {
        self.total += o.total;
        self.exact_expected += o.exact_expected;
        self.exact_correct += o.exact_correct;
        self.line_correct += o.line_correct;
        self.wrong += o.wrong;
        self.page_only += o.page_only;
        self.missing += o.missing;
        for (k, v) in &o.misses {
            *self.misses.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.by_case {
            let e = self.by_case.entry(k.clone()).or_default();
            e.total += v.total;
            e.exact += v.exact;
            e.line += v.line;
            e.wrong += v.wrong;
            e.page += v.page;
        }
    }
}

fn ratio(a: usize, b: usize) -> f64 {
    if b == 0 { 1.0 } else { a as f64 / b as f64 }
}

/// Run the real import on an annotated PDF and score it against the truth.
pub fn evaluate(
    fx: &Fixture,
    pdfium: &pdfium_render::prelude::Pdfium,
    pdf: &[u8],
    truths: &[Truth],
    use_synctex: bool,
) -> Result<(Metrics, Vec<Item>), String> {
    let extracted = extract(pdfium, pdf, Limits::default()).map_err(|e| e.to_string())?;
    let texts: HashMap<u32, PageText> = extracted.texts.into_iter().map(|t| (t.page, t)).collect();
    let input = Input {
        round: "corpus",
        annotations: &extracted.annotations,
        boxes: &extracted.boxes,
        texts: &texts,
        synctex: use_synctex.then_some(&fx.synctex),
        project_root: &fx.root,
        sources: &fx.sources,
        anonymize: false,
    };
    let items = import(&input);
    let by_nm: HashMap<&str, &Item> = items
        .iter()
        .filter_map(|i| match &i.origin {
            Origin::Pdf { nm: Some(nm), .. } => Some((nm.as_str(), i)),
            _ => None,
        })
        .collect();
    let mut m = Metrics::default();
    for t in truths {
        m.total += 1;
        if t.case.expects_exact() {
            m.exact_expected += 1;
        }
        let cm = m.by_case.entry(format!("{:?}", t.case)).or_default();
        cm.total += 1;
        let Some(item) = by_nm.get(t.nm.as_str()) else {
            m.missing += 1;
            cm.page += 1;
            if t.case.expects_exact() {
                *m.misses.entry(Miss::Other.label().to_owned()).or_default() += 1;
            }
            continue;
        };
        let src = fx.sources.get(&t.file).expect("truth file exists");
        let line_ok = item.target.as_ref().is_some_and(|tg| {
            tg.file == t.file && tg.line >= t.lines.start && tg.line < t.lines.end
        });
        let exact_ok = item.target.as_ref().is_some_and(|tg| {
            tg.file == t.file && {
                let r = tg.range.as_range();
                r == t.range
                    || (!t.range.is_empty()
                        && src.text[r].trim() == src.text[t.range.clone()].trim())
            }
        });
        if t.case.expects_exact() && !(item.anchor.confidence == Confidence::Exact && exact_ok) {
            let marked = match &item.origin {
                Origin::Pdf { marked_text, .. } => marked_text.as_str(),
                _ => "",
            };
            let why = classify_miss(fx, t, Some(item), marked);
            if std::env::var_os("PROOFBACK_CORPUS_DEBUG").is_some() {
                eprintln!(
                    "MISS {:?} {:?} {:?} {:?} {}",
                    why, t.case, item.anchor.confidence, marked, item.anchor.reason
                );
            }
            *m.misses.entry(why.label().to_owned()).or_default() += 1;
        }
        match item.anchor.confidence {
            Confidence::Exact if exact_ok => {
                m.exact_correct += 1;
                m.line_correct += 1;
                cm.exact += 1;
            }
            Confidence::Exact | Confidence::Line if !line_ok => {
                m.wrong += 1;
                cm.wrong += 1;
            }
            Confidence::Exact | Confidence::Line | Confidence::Region => {
                m.line_correct += usize::from(line_ok);
                cm.line += 1;
            }
            Confidence::Page => {
                m.page_only += 1;
                cm.page += 1;
            }
        }
    }
    Ok((m, items))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_deterministic() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        assert_eq!(
            (0..5).map(|_| a.next_u64()).collect::<Vec<_>>(),
            (0..5).map(|_| b.next_u64()).collect::<Vec<_>>()
        );
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn quad_orders() {
        let c = proofback_pdf::TextChar {
            c: 'a',
            bbox: [10.0, 20.0, 15.0, 30.0],
        };
        assert_eq!(
            quads_for(&[c], 0)[0],
            [10.0, 30.0, 15.0, 30.0, 10.0, 20.0, 15.0, 20.0]
        );
        assert_eq!(
            quads_for(&[c], 1)[0],
            [10.0, 20.0, 15.0, 20.0, 15.0, 30.0, 10.0, 30.0]
        );
    }
}
