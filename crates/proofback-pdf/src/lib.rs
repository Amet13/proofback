//! PDF access for proofback.
//!
//! - [`annots`]: read and write annotation dictionaries with `lopdf` (pure Rust).
//!   This covers everything PDFium's public API cannot do safely: unique names,
//!   reply chains (`/IRT`), writing reply notes, and stripping metadata.
//! - [`text`]: positioned page text from PDFium, used to read the words under a
//!   highlight even when the annotating app did not store them.
//!
//! Coordinates follow PDF conventions: points, origin at the bottom-left of the
//! page's media box.

pub mod annots;
pub mod text;

pub use annots::{
    AnnotationSpec, IGNORED, Limits, MAX_INK_POINTS, PageBox, PdfAnnotation, Skipped,
    read_annotations, read_annotations_report, strip_metadata, write_annotations,
};
pub use text::{MarkedText, PageText, TextChar, TextExtractor, load_pdfium, marked_text};

/// Errors from the PDF layer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read the PDF: {0}")]
    Parse(String),
    #[error("the PDF is encrypted; remove the password and try again")]
    Encrypted,
    #[error("the PDF exceeds the {what} limit ({limit})")]
    LimitExceeded { what: &'static str, limit: u64 },
    #[error(
        "PDFium is not available: {0}. Set PROOFBACK_PDFIUM to the library path or run `cargo xtask pdfium`"
    )]
    PdfiumMissing(String),
    #[error("PDFium error: {0}")]
    Pdfium(String),
    #[error("could not write the PDF: {0}")]
    Write(String),
}

/// Everything proofback needs from a review PDF.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Extracted {
    pub boxes: Vec<PageBox>,
    pub annotations: Vec<PdfAnnotation>,
    /// Text of every page that carries at least one annotation.
    pub texts: Vec<PageText>,
    /// Annotations that are not reviewer feedback, per page and subtype.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<Skipped>,
}

/// For the locator: page boxes, and the text of `pages` when PDFium is given.
/// Pages that are not in the PDF are left out. Annotations are not read.
pub fn extract_pages(
    pdfium: Option<&pdfium_render::prelude::Pdfium>,
    bytes: &[u8],
    limits: Limits,
    pages: &[u32],
) -> Result<Extracted, Error> {
    let (boxes, _) = read_annotations(bytes, limits)?;
    let mut texts = Vec::new();
    if let Some(p) = pdfium {
        let mut wanted: Vec<u32> = pages
            .iter()
            .copied()
            .filter(|n| boxes.iter().any(|b| b.page == *n))
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        if !wanted.is_empty() {
            let ex = TextExtractor::open(p, bytes)?;
            for n in wanted {
                texts.push(ex.page(n)?);
            }
        }
    }
    Ok(Extracted {
        boxes,
        annotations: Vec::new(),
        texts,
        skipped: Vec::new(),
    })
}

/// Read annotations and the text of annotated pages.
pub fn extract(
    pdfium: &pdfium_render::prelude::Pdfium,
    bytes: &[u8],
    limits: Limits,
) -> Result<Extracted, Error> {
    let (boxes, annotations, skipped) = read_annotations_report(bytes, limits)?;
    let mut pages: Vec<u32> = annotations.iter().map(|a| a.page).collect();
    pages.sort_unstable();
    pages.dedup();
    let mut texts = Vec::with_capacity(pages.len());
    if !pages.is_empty() {
        let ex = TextExtractor::open(pdfium, bytes)?;
        for p in pages {
            texts.push(ex.page(p)?);
        }
    }
    Ok(Extracted {
        boxes,
        annotations,
        texts,
        skipped,
    })
}
