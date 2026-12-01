#![no_main]
//! The PDF annotation reader (`proofback_pdf::read_annotations_report`), on raw bytes
//! and on a valid PDF whose `Ink` annotation has an `/InkList` built from the input
//! (nested arrays, numbers, references, names), so `/InkList` parsing is reached.
use libfuzzer_sys::fuzz_target;
use lopdf::{Document, Object, dictionary};
use proofback_pdf::{Limits, read_annotations_report};

const LIMITS: Limits = Limits {
    max_bytes: 1 << 22,
    max_pages: 64,
    max_annotations: 1_000,
};

/// An object tree from the input bytes, at most `depth` levels deep.
fn object(data: &mut &[u8], depth: u8) -> Object {
    let Some((&op, rest)) = data.split_first() else {
        return Object::Null;
    };
    *data = rest;
    let mut take = |n: usize| {
        let n = n.min(data.len());
        let (a, b) = data.split_at(n);
        *data = b;
        a.to_vec()
    };
    match op % 8 {
        0 | 1 if depth > 0 => {
            let len = take(1).first().copied().unwrap_or(0) % 24;
            Object::Array((0..len).map(|_| object(data, depth - 1)).collect())
        }
        2 => {
            let b = take(4);
            let mut a = [0u8; 4];
            a[..b.len()].copy_from_slice(&b);
            Object::Real(f32::from_le_bytes(a))
        }
        3 => Object::Integer(i64::from(take(1).first().copied().unwrap_or(0) as i8)),
        4 => Object::Reference((u32::from(take(1).first().copied().unwrap_or(0)), 0)),
        5 => Object::Name(take(3)),
        6 => Object::String(take(4), lopdf::StringFormat::Literal),
        _ => Object::Real(f32::from(take(1).first().copied().unwrap_or(0)) - 64.0),
    }
}

fuzz_target!(|data: &[u8]| {
    let _ = read_annotations_report(data, LIMITS);

    let mut rest = data;
    let ink = object(&mut rest, 3);
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let annot = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Ink",
        "Rect" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        "InkList" => ink,
    });
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Annots" => vec![annot.into()],
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    if doc.save_to(&mut bytes).is_ok()
        && let Ok((_, annots, _)) = read_annotations_report(&bytes, LIMITS)
    {
        for a in &annots {
            assert!(a.ink.iter().map(Vec::len).sum::<usize>() <= proofback_pdf::MAX_INK_POINTS);
            let _ = a.ink_bbox();
        }
    }
});
