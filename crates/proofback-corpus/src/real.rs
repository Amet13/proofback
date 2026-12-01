//! Real-world set: PDFs that people annotated in real PDF applications, donated
//! under the rules in `fixtures/real/README.md`.
//!
//! Each donation is a directory `fixtures/real/<name>/` with
//!
//! - `review.pdf`: the annotated PDF, built from one of the fixture projects;
//! - `manifest.toml`: which application wrote the annotations and on which build;
//! - `truth.json`: for each annotation, the source range it refers to.
//!
//! [`load_all`] reads every donation, [`evaluate_real`] scores the import against the
//! truth with the metrics of plan §12, and [`validate_dir`] checks a donation before
//! it is committed (`cargo xtask real-check <dir>`).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use proofback_anchor::{Input, import};
use proofback_model::{Confidence, Item, Kind, Origin};
use proofback_pdf::{Limits, PageText, extract, read_annotations};
use serde::{Deserialize, Serialize};

use crate::{Fixture, Metrics};

/// File names inside a donation directory.
pub const MANIFEST: &str = "manifest.toml";
pub const TRUTH: &str = "truth.json";
pub const PDF: &str = "review.pdf";

/// Size limits for donated files (they are untrusted input).
const MAX_PDF_BYTES: u64 = 64 << 20;
const MAX_TEXT_BYTES: u64 = 4 << 20;

/// `manifest.toml`: provenance of one donated PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The application that wrote the annotations, e.g. `Adobe Acrobat Reader`.
    pub app: String,
    /// Its version, e.g. `2026.001`.
    pub app_version: String,
    /// Operating system or device, e.g. `macOS 26.1` or `iPadOS 26`.
    pub os: String,
    /// The fixture project the PDF was built from, a directory under `fixtures/`.
    pub project: String,
    /// The git commit of the fixture sources the PDF was built from.
    pub commit: String,
    /// Licence of the donation; must be `CC-BY-4.0`.
    pub license: String,
}

/// Which annotation an entry of `truth.json` describes: its `/NM` when the
/// application wrote one, otherwise its page and `/Rect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// `[x0, y0, x1, y1]` in PDF points, as in the annotation's `/Rect`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f32; 4]>,
}

/// One entry of `truth.json`. The location fields have the units of `Target` in
/// `proofback-model`: 1-based lines, 1-based code-point columns, `end_column`
/// exclusive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RealTruth {
    pub annotation: AnnotationRef,
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
    pub kind: Kind,
}

/// `truth.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TruthFile {
    pub items: Vec<RealTruth>,
}

/// One loaded donation.
#[derive(Debug, Clone)]
pub struct RealPdf {
    pub name: String,
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub truth: Vec<RealTruth>,
    pub pdf: Vec<u8>,
}

/// Results for one evaluation of the real-world set.
#[derive(Debug, Clone, Default)]
pub struct RealReport {
    pub all: Metrics,
    /// Per application (`app` of the manifest).
    pub by_app: BTreeMap<String, Metrics>,
    /// Items whose `kind` matched the truth.
    pub kind_correct: usize,
}

fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > max {
        return Err(format!("{} is larger than {max} bytes", path.display()));
    }
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_text(path: &Path) -> Result<String, String> {
    String::from_utf8(read_limited(path, MAX_TEXT_BYTES)?)
        .map_err(|_| format!("{} is not UTF-8", path.display()))
}

/// Parse a manifest and check its fields.
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let m: Manifest = toml::from_str(text).map_err(|e| format!("{MANIFEST}: {e}"))?;
    for (k, v) in [
        ("app", &m.app),
        ("app_version", &m.app_version),
        ("os", &m.os),
        ("project", &m.project),
        ("commit", &m.commit),
    ] {
        if v.trim().is_empty() {
            return Err(format!("{MANIFEST}: `{k}` is empty"));
        }
    }
    if m.license != "CC-BY-4.0" {
        return Err(format!(
            "{MANIFEST}: `license` must be \"CC-BY-4.0\", not {:?}",
            m.license
        ));
    }
    if m.project.contains(['/', '\\', '.']) {
        return Err(format!(
            "{MANIFEST}: `project` must name a directory under fixtures/, not {:?}",
            m.project
        ));
    }
    if !(7..=40).contains(&m.commit.len()) || !m.commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "{MANIFEST}: `commit` must be a git commit hash, not {:?}",
            m.commit
        ));
    }
    Ok(m)
}

/// Parse a truth file and check every entry.
pub fn parse_truth(text: &str) -> Result<Vec<RealTruth>, String> {
    let t: TruthFile = serde_json::from_str(text).map_err(|e| format!("{TRUTH}: {e}"))?;
    for (i, e) in t.items.iter().enumerate() {
        let at = format!("{TRUTH}: item {i}");
        let a = &e.annotation;
        if a.nm.is_none() && (a.page.is_none() || a.rect.is_none()) {
            return Err(format!(
                "{at}: `annotation` needs `nm`, or `page` and `rect`"
            ));
        }
        if a.page == Some(0) {
            return Err(format!("{at}: pages are 1-based"));
        }
        if e.file.is_empty()
            || e.file.starts_with('/')
            || e.file.contains('\\')
            || e.file
                .split('/')
                .any(|c| c == ".." || c == "." || c.is_empty())
        {
            return Err(format!(
                "{at}: `file` must be relative to the project with `/`, not {:?}",
                e.file
            ));
        }
        if e.line == 0 || e.column == 0 || e.end_line == 0 || e.end_column == 0 {
            return Err(format!("{at}: lines and columns are 1-based"));
        }
        if (e.end_line, e.end_column) < (e.line, e.column) {
            return Err(format!("{at}: the end is before the start"));
        }
    }
    Ok(t.items)
}

/// Load one donation directory.
pub fn load_dir(dir: &Path) -> Result<RealPdf, String> {
    let manifest = parse_manifest(&read_text(&dir.join(MANIFEST))?)?;
    let truth = parse_truth(&read_text(&dir.join(TRUTH))?)?;
    let pdf = read_limited(&dir.join(PDF), MAX_PDF_BYTES)?;
    Ok(RealPdf {
        name: dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        dir: dir.to_path_buf(),
        manifest,
        truth,
        pdf,
    })
}

/// Every donation under `root` (normally `fixtures/real`), sorted by name. A
/// missing or empty directory gives an empty list.
pub fn load_all(root: &Path) -> Result<Vec<RealPdf>, String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Ok(Vec::new());
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.symlink_metadata().is_ok_and(|m| m.is_symlink()))
        .collect();
    dirs.sort();
    dirs.iter().map(|d| load_dir(d)).collect()
}

/// Find the imported item for a truth entry: by `/NM`, else by page and `/Rect`
/// (within one point).
fn find<'a>(items: &'a [Item], a: &AnnotationRef) -> Option<&'a Item> {
    items.iter().find(|it| {
        let Origin::Pdf { page, nm, rect, .. } = &it.origin else {
            return false;
        };
        match (&a.nm, a.page, a.rect) {
            (Some(want), _, _) => nm.as_deref() == Some(want.as_str()),
            (None, Some(p), Some(r)) => {
                *page == p && rect.iter().zip(r).all(|(x, y)| (x - y).abs() <= 1.0)
            }
            _ => false,
        }
    })
}

/// Score imported items against the truth of one donation.
pub fn score(items: &[Item], truth: &[RealTruth]) -> (Metrics, usize) {
    let mut m = Metrics::default();
    let mut kinds = 0;
    for t in truth {
        m.total += 1;
        m.exact_expected += 1;
        let Some(item) = find(items, &t.annotation) else {
            m.missing += 1;
            continue;
        };
        kinds += usize::from(item.kind == t.kind);
        let tg = item.target.as_ref().filter(|tg| tg.file == t.file);
        let line_ok = tg.is_some_and(|tg| tg.line >= t.line && tg.line <= t.end_line);
        let exact_ok = tg.is_some_and(|tg| {
            (tg.line, tg.column, tg.end_line, tg.end_column)
                == (t.line, t.column, t.end_line, t.end_column)
        });
        match item.anchor.confidence {
            Confidence::Exact if exact_ok => {
                m.exact_correct += 1;
                m.line_correct += 1;
            }
            Confidence::Exact | Confidence::Line if !line_ok => m.wrong += 1,
            Confidence::Exact | Confidence::Line | Confidence::Region => {
                m.line_correct += usize::from(line_ok);
            }
            Confidence::Page => m.page_only += 1,
        }
    }
    (m, kinds)
}

/// Import every donation against its fixture project and score it.
/// `fixtures` is the directory that holds the projects named in the manifests.
pub fn evaluate_real(
    set: &[RealPdf],
    fixtures: &Path,
    pdfium: &pdfium_render::prelude::Pdfium,
    use_synctex: bool,
) -> Result<RealReport, String> {
    let mut report = RealReport::default();
    let mut loaded: HashMap<String, Fixture> = HashMap::new();
    for r in set {
        if !loaded.contains_key(&r.manifest.project) {
            let fx = Fixture::load(&fixtures.join(&r.manifest.project))
                .map_err(|e| format!("{}: project {}: {e}", r.name, r.manifest.project))?;
            loaded.insert(r.manifest.project.clone(), fx);
        }
        let fx = &loaded[&r.manifest.project];
        let ex =
            extract(pdfium, &r.pdf, Limits::default()).map_err(|e| format!("{}: {e}", r.name))?;
        let texts: HashMap<u32, PageText> = ex.texts.into_iter().map(|t| (t.page, t)).collect();
        let input = Input {
            round: "real",
            annotations: &ex.annotations,
            boxes: &ex.boxes,
            texts: &texts,
            synctex: use_synctex.then_some(&fx.synctex),
            project_root: &fx.root,
            sources: &fx.sources,
            anonymize: false,
        };
        let items = import(&input);
        let (m, kinds) = score(&items, &r.truth);
        report.all.merge(&m);
        report.kind_correct += kinds;
        report
            .by_app
            .entry(r.manifest.app.clone())
            .or_default()
            .merge(&m);
    }
    Ok(report)
}

fn pct(x: f64) -> String {
    format!("{:.1}%", x * 100.0)
}

/// The metrics of plan §12 per application, as a plain-text table.
pub fn table(report: &RealReport) -> String {
    let mut rows = vec![[
        "app".to_owned(),
        "items".to_owned(),
        "exact".to_owned(),
        "line".to_owned(),
        "wrong".to_owned(),
        "page".to_owned(),
    ]];
    let mut add = |name: &str, m: &Metrics| {
        rows.push([
            name.to_owned(),
            m.total.to_string(),
            pct(m.exact_recall()),
            pct(m.line_rate()),
            pct(m.wrong_rate()),
            pct(m.page_rate()),
        ]);
    };
    for (app, m) in &report.by_app {
        add(app, m);
    }
    add("all", &report.all);
    let widths: Vec<usize> = (0..6)
        .map(|c| rows.iter().map(|r| r[c].chars().count()).max().unwrap_or(0))
        .collect();
    rows.iter()
        .map(|r| {
            r.iter()
                .zip(&widths)
                .enumerate()
                .map(|(i, (cell, w))| {
                    if i == 0 {
                        format!("{cell:<w$}")
                    } else {
                        format!("{cell:>w$}")
                    }
                })
                .collect::<Vec<_>>()
                .join("  ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What [`validate_dir`] found in a valid donation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validated {
    pub items: usize,
    pub annotations: usize,
}

/// Check a donation directory before it is committed:
///
/// - the manifest parses and has every field;
/// - the PDF opens and its annotations can be read;
/// - the truth file matches the format and names only existing annotations;
/// - the PDF metadata (`/Info` `/Author`, XMP `dc:creator`) names no author, and every
///   annotation author (`/T`) is empty or `Reviewer N`.
pub fn validate_dir(dir: &Path) -> Result<Validated, Vec<String>> {
    let mut errors = Vec::new();
    let manifest = read_text(&dir.join(MANIFEST)).and_then(|t| parse_manifest(&t));
    if let Err(e) = &manifest {
        errors.push(e.clone());
    }
    let truth = read_text(&dir.join(TRUTH)).and_then(|t| parse_truth(&t));
    if let Err(e) = &truth {
        errors.push(e.clone());
    }
    let pdf = read_limited(&dir.join(PDF), MAX_PDF_BYTES);
    let mut annotations = 0;
    match &pdf {
        Err(e) => errors.push(e.clone()),
        Ok(bytes) => {
            errors.extend(metadata_authors(bytes));
            match read_annotations(bytes, Limits::default()) {
                Err(e) => errors.push(format!("{PDF}: cannot read: {e}")),
                Ok((_, annots)) => {
                    annotations = annots.len();
                    for a in &annots {
                        if let Some(t) = a.author.as_deref().map(str::trim)
                            && !t.is_empty()
                            && !is_anonymous(t)
                        {
                            errors.push(format!(
                                "{PDF}: annotation {} on page {} has the author {t:?}; replace it with \"Reviewer 1\"",
                                a.index, a.page
                            ));
                        }
                    }
                    if let Ok(truth) = &truth {
                        for (i, t) in truth.iter().enumerate() {
                            let a = &t.annotation;
                            let hit = annots.iter().any(|x| match (&a.nm, a.page, a.rect) {
                                (Some(nm), _, _) => x.nm.as_deref() == Some(nm.as_str()),
                                (None, Some(p), Some(r)) => {
                                    x.page == p
                                        && x.rect.iter().zip(r).all(|(u, v)| (u - v).abs() <= 1.0)
                                }
                                _ => false,
                            });
                            if !hit {
                                errors.push(format!(
                                    "{TRUTH}: item {i} names no annotation in {PDF}"
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    if let Ok(m) = &manifest
        && let Some(parent) = dir.parent().and_then(Path::parent)
        && !parent.join(&m.project).join("main.tex").is_file()
        && !parent.join(&m.project).join("main.typ").is_file()
    {
        errors.push(format!(
            "{MANIFEST}: no fixture project {:?} next to fixtures/real",
            m.project
        ));
    }
    if errors.is_empty() {
        Ok(Validated {
            items: truth.map(|t| t.len()).unwrap_or_default(),
            annotations,
        })
    } else {
        Err(errors)
    }
}

fn is_anonymous(author: &str) -> bool {
    author
        .strip_prefix("Reviewer ")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Author names in the document metadata: `/Info` `/Author` and XMP `dc:creator`.
fn metadata_authors(bytes: &[u8]) -> Vec<String> {
    let mut errors = Vec::new();
    let doc = match lopdf::Document::load_mem(bytes) {
        Ok(d) => d,
        Err(e) => return vec![format!("{PDF}: does not open: {e}")],
    };
    let info = doc.trailer.get(b"Info").ok().and_then(|o| match o {
        lopdf::Object::Reference(id) => doc.get_dictionary(*id).ok(),
        lopdf::Object::Dictionary(d) => Some(d),
        _ => None,
    });
    if let Some(info) = info
        && let Ok(lopdf::Object::String(s, _)) = info.get(b"Author")
    {
        let name = lopdf::decode_text_string(&lopdf::Object::String(
            s.clone(),
            lopdf::StringFormat::Literal,
        ))
        .unwrap_or_else(|_| String::from_utf8_lossy(s).into_owned());
        if !name.trim().is_empty() {
            errors.push(format!(
                "{PDF}: the document metadata names an author ({name:?}); remove /Author"
            ));
        }
    }
    let catalog = doc.catalog().ok();
    if let Some(id) = catalog
        .and_then(|c| c.get(b"Metadata").ok())
        .and_then(|o| o.as_reference().ok())
        && let Ok(stream) = doc.get_object(id).and_then(lopdf::Object::as_stream)
    {
        let xmp = stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone());
        let xmp = String::from_utf8_lossy(&xmp);
        if let Some(start) = xmp.find("<dc:creator") {
            let rest = &xmp[start..];
            let end = rest.find("</dc:creator>").unwrap_or(rest.len());
            let inner: String = strip_tags(&rest[..end]);
            if !inner.trim().is_empty() {
                errors.push(format!(
                    "{PDF}: the XMP metadata names an author ({:?}); remove dc:creator",
                    inner.trim()
                ));
            }
        }
    }
    errors
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}
