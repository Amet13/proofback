//! Conference reviews (pasted text or `OpenReview` JSON) split into numbered points,
//! one note per weakness or question, tagged with the reviewer.
//!
//! Review text is untrusted: every value is bounded, and nothing in it is interpreted
//! beyond splitting.

use std::sync::LazyLock;

use regex::Regex;

use super::{Note, fill};

const MAX_REVIEWERS: usize = 100;
const MAX_POINTS: usize = 5000;
const MAX_POINT_CHARS: usize = 2000;

static REVIEWER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^[#*_=\s-]*(?:official\s+)?review(?:er)?\s*#?\s*([A-Za-z0-9]{1,12})?[\s*_:.=\-]*(?:\([^)]{0,60}\))?[\s*_:.=\-]*(?:[–—-]\s+[A-Za-z][A-Za-z ,]{0,40})?$",
    )
    .expect("regex")
});
/// `Official Review of Submission123 by Reviewer aBcD` (pasted `OpenReview` pages).
static OR_REVIEWER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[#*_=\s-]*official\s+review\s+of\s+submission\s*\d*\s+by\s+reviewer\s+([A-Za-z0-9]{1,12})[\s*_:.=\-]*$")
        .expect("regex")
});
/// A meta-review, area chair or decision block (`OpenReview`, `HotCRP`, CMT).
static META: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^[#*_=\s-]*(?:meta[\s-]?review(?:er)?|area\s+chairs?(?:\s+(?:review|comments?|decision|meta[\s-]?review))?|ac\s+(?:review|decision|comments?)|(?:senior\s+)?(?:area\s+chair|pc\s+chair|program\s+chairs?)\s+(?:review|comments?|decision)|(?:final\s+)?decision)[\s*_:.=\-]*(?:\([^)]{0,60}\))?[\s*_:.=\-]*$",
    )
    .expect("regex")
});
static HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[#*_\s]*([A-Za-z][A-Za-z /&-]{2,40}?)[\s*_]*:?[\s*_]*$").expect("regex")
});
static LEADING_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[(（]\s*\d{1,3}\s*[)）]\s*|(?:[WQLC]\s?)?\d{1,3}\s*[.):．）]\s+)")
        .expect("regex")
});

/// Section titles whose items are points to answer.
const WANTED: [&str; 8] = [
    "weakness",
    "question",
    "limitation",
    "concern",
    "cons",
    "main review",
    "comments for",
    "suggestion",
];
/// Section titles that are not.
const SKIPPED: [&str; 10] = [
    "score",
    "summary",
    "strength",
    "pros",
    "rating",
    "confidence",
    "soundness",
    "presentation",
    "contribution",
    "recommendation",
];

/// Section titles of a meta-review that list conditions for acceptance.
const REQUIRED: [&str; 9] = [
    "required change",
    "changes required",
    "required revision",
    "revisions required",
    "required action",
    "mandatory",
    "must fix",
    "must-fix",
    "condition",
];

fn is_required(title: &str) -> bool {
    let t = title.to_lowercase();
    REQUIRED.iter().any(|w| t.contains(w))
}

fn section_kind(title: &str) -> Option<bool> {
    let t = title.to_lowercase();
    if is_required(&t) || WANTED.iter().any(|w| t.contains(w)) {
        Some(true)
    } else if SKIPPED.iter().any(|w| t.contains(w)) {
        Some(false)
    } else {
        None
    }
}

/// A bullet mark followed by a space (so `**Weaknesses**` and `-5%` are not bullets).
fn bullet_rest(s: &str) -> Option<&str> {
    let r = s.strip_prefix(['-', '*', '•', '–', '—', '·'])?;
    r.starts_with(char::is_whitespace).then(|| r.trim_start())
}

fn is_item_start(s: &str) -> bool {
    bullet_rest(s).is_some() || LEADING_NUMBER.is_match(s)
}

fn strip_item(s: &str) -> &str {
    if let Some(r) = bullet_rest(s) {
        return r;
    }
    match LEADING_NUMBER.find(s) {
        Some(m) => s[m.end()..].trim_start(),
        None => s,
    }
}

/// Split one block of review text into points: bullets or numbered items when there
/// are any, otherwise paragraphs. Returns `(1-based line offset, text)`.
fn split_points(text: &str) -> Vec<(u32, String)> {
    let lines: Vec<(u32, &str)> = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i as u32 + 1, l.trim()))
        .collect();
    let itemised = lines.iter().any(|(_, l)| is_item_start(l));
    let mut out: Vec<(u32, String)> = Vec::new();
    let mut open = false;
    for (n, l) in lines {
        if l.is_empty() {
            if !itemised {
                open = false;
            }
            continue;
        }
        if itemised && is_item_start(l) {
            out.push((n, strip_item(l).to_owned()));
            open = true;
        } else if open {
            let last = out.last_mut().expect("open implies a point");
            last.1.push(' ');
            last.1.push_str(l);
        } else if !itemised || !out.is_empty() || !l.is_empty() {
            // Text before the first item (itemised) is lead-in prose: keep it only
            // when there are no items at all.
            if !itemised {
                out.push((n, l.to_owned()));
                open = true;
            }
        }
    }
    out
}

/// `None.` or `N/A` under a Limitations heading is an answer, not a point to address.
fn is_placeholder(p: &str) -> bool {
    let t = p
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '/');
    matches!(
        t.to_lowercase().as_str(),
        "none" | "n/a" | "na" | "nil" | "no" | "nothing" | "not applicable" | ""
    )
}

fn note(reviewer: &str, line: u32, text: &str) -> Note {
    let mut n = Note {
        line,
        text: text.chars().take(MAX_POINT_CHARS).collect(),
        reviewer: Some(reviewer.to_owned()),
        ..Note::default()
    };
    fill(&mut n);
    n
}

/// Pasted review text. Reviews start at lines such as `Reviewer 2` or `Review #3`;
/// weaknesses, questions and limitations become points. Without those headings,
/// every bullet, numbered item or paragraph of a review is a point.
pub fn parse_text(text: &str) -> Vec<Note> {
    // (section filter, required changes, lines) per section of a review.
    type Section = (Option<bool>, bool, Vec<(u32, String)>);
    struct Block {
        name: String,
        meta: bool,
        sections: Vec<Section>,
    }
    let mut blocks: Vec<Block> = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (i, raw) in text.lines().enumerate().take(50_000) {
        let line = raw.trim_end();
        let t = line.trim();
        if META.is_match(t) {
            if blocks.len() >= MAX_REVIEWERS {
                break;
            }
            blocks.push(Block {
                name: "Meta-review".into(),
                meta: true,
                sections: Vec::new(),
            });
            continue;
        }
        if let Some(c) = REVIEWER.captures(t).or_else(|| OR_REVIEWER.captures(t)) {
            if blocks.len() >= MAX_REVIEWERS {
                break;
            }
            let name = match c.get(1) {
                Some(m) => format!("Reviewer {}", m.as_str()),
                None => format!("Reviewer {}", blocks.len() + 1),
            };
            blocks.push(Block {
                name,
                meta: false,
                sections: Vec::new(),
            });
            continue;
        }
        if blocks.is_empty() {
            if t.is_empty() {
                continue;
            }
            blocks.push(Block {
                name: "Reviewer 1".into(),
                meta: false,
                sections: Vec::new(),
            });
        }
        let block = blocks.last_mut().expect("pushed");
        let header_title = t.strip_prefix("##").unwrap_or(t);
        if !t.is_empty()
            && !is_item_start(t)
            && t.chars().count() <= 60
            && let Some(h) = HEADER.captures(header_title)
            && let Some(kind) = section_kind(&h[1])
        {
            block
                .sections
                .push((Some(kind), is_required(&h[1]), Vec::new()));
            continue;
        }
        // `Weaknesses: text on the same line` (CMT, HotCRP exports).
        if !is_item_start(t)
            && let Some((head, rest)) = t.split_once(':')
            && head.chars().count() <= 40
            && !rest.trim().is_empty()
            && let Some(h) = HEADER.captures(head.trim_start_matches("##"))
            && let Some(kind) = section_kind(&h[1])
        {
            block
                .sections
                .push((Some(kind), is_required(&h[1]), Vec::new()));
            block
                .sections
                .last_mut()
                .expect("pushed")
                .2
                .push((i as u32 + 1, rest.trim().to_owned()));
            continue;
        }
        if block.sections.is_empty() {
            block.sections.push((None, false, Vec::new()));
        }
        block
            .sections
            .last_mut()
            .expect("pushed")
            .2
            .push((i as u32 + 1, line.to_owned()));
    }
    let mut notes = Vec::new();
    for b in blocks {
        let has_named = b.sections.iter().any(|(k, ..)| *k == Some(true));
        for (kind, required, lines) in b.sections {
            let keep = match kind {
                Some(k) => k,
                // Decision prose of a meta-review is not a list of points.
                None => !has_named && !b.meta,
            };
            if !keep {
                continue;
            }
            let first = lines.first().map_or(1, |l| l.0);
            let body: String = lines
                .iter()
                .map(|l| l.1.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            for (off, p) in split_points(&body) {
                if is_placeholder(&p) {
                    continue;
                }
                if notes.len() >= MAX_POINTS {
                    return notes;
                }
                let mut n = note(&b.name, first + off - 1, &p);
                n.mandatory = required;
                notes.push(n);
            }
        }
    }
    notes
}

fn value_text(v: &serde_json::Value) -> Option<&str> {
    match v {
        serde_json::Value::String(s) => Some(s),
        serde_json::Value::Object(o) => o.get("value").and_then(|x| x.as_str()),
        _ => None,
    }
}

/// Review fields whose text holds points.
const FIELDS: [&str; 8] = [
    "review",
    "strengths_and_weaknesses",
    "weaknesses",
    "questions",
    "limitations",
    "weaknesses_and_questions",
    "concerns",
    "main_review",
];

/// `OpenReview` JSON: a list of notes, or an object with a `notes`, `reviews` or
/// `details.directReplies` list. Notes without a weaknesses, questions or similar
/// field (decisions, rebuttals, comments) are skipped.
pub fn parse_openreview(json: &str) -> Result<Vec<Note>, String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("not valid JSON: {e}"))?;
    let list: &[serde_json::Value] = match &root {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(o) => ["notes", "reviews"]
            .iter()
            .find_map(|k| o.get(*k).and_then(|v| v.as_array()))
            .or_else(|| {
                o.get("details")
                    .and_then(|d| d.get("directReplies"))
                    .and_then(|v| v.as_array())
            })
            .map(Vec::as_slice)
            .ok_or("no list of notes found (expected `notes` or `reviews`)")?,
        _ => return Err("expected a list of notes".into()),
    };
    let mut notes = Vec::new();
    let mut reviewers = 0;
    for (idx, entry) in list.iter().enumerate().take(MAX_REVIEWERS) {
        let Some(content) = entry.get("content").and_then(|c| c.as_object()) else {
            continue;
        };
        let texts: Vec<&str> = FIELDS
            .iter()
            .filter_map(|f| content.get(*f).and_then(value_text))
            .filter(|s| !s.trim().is_empty())
            .collect();
        if texts.is_empty() {
            continue;
        }
        reviewers += 1;
        let name = entry
            .get("signatures")
            .and_then(|s| s.as_array())
            .and_then(|s| s.first())
            .and_then(|s| s.as_str())
            .and_then(|s| s.rsplit('/').next())
            .and_then(|s| s.strip_prefix("Reviewer_"))
            .filter(|s| {
                !s.is_empty() && s.len() <= 12 && s.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            .map_or_else(
                || format!("Reviewer {reviewers}"),
                |s| format!("Reviewer {s}"),
            );
        for t in texts {
            for (_, p) in split_points(t) {
                if notes.len() >= MAX_POINTS {
                    return Ok(notes);
                }
                notes.push(note(&name, idx as u32 + 1, &p));
            }
        }
    }
    Ok(notes)
}

/// Text of a saved web page (an `OpenReview` forum page saved as HTML): scripts and
/// styles dropped, block tags turned into line breaks, other tags removed, common
/// entities decoded. Nothing in the page is interpreted beyond that.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while i < html.len() {
        let rest = &html[i..];
        if rest.starts_with('<') {
            let Some(end) = rest.find('>') else { break };
            let tag = lower[i + 1..i + end].trim_start_matches('/');
            let name: String = tag
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            if (name == "script" || name == "style") && !lower[i + 1..i + end].starts_with('/') {
                let close = format!("</{name}");
                match lower[i..].find(&close) {
                    Some(c) => {
                        i += c;
                        continue;
                    }
                    None => break,
                }
            }
            if matches!(
                name.as_str(),
                "p" | "br"
                    | "li"
                    | "div"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "tr"
                    | "ul"
                    | "ol"
            ) {
                out.push('\n');
            }
            i += end + 1;
        } else {
            let next = rest.find('<').unwrap_or(rest.len());
            out.push_str(&rest[..next]);
            i += next;
        }
    }
    let out = decode_entities(&out);
    let out = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    // Collapse runs of blank lines and trailing spaces.
    let mut text = String::new();
    let mut blank = false;
    for l in out.lines() {
        let l = l.trim_end();
        if l.trim().is_empty() {
            if !blank {
                text.push('\n');
            }
            blank = true;
        } else {
            text.push_str(l.trim_start());
            text.push('\n');
            blank = false;
        }
    }
    text
}

/// Numeric entities and the few named ones that reviews use (`&#x27;`, `&rsquo;`, ...).
fn decode_entities(s: &str) -> String {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"&(?:#[xX]([0-9a-fA-F]{1,6})|#([0-9]{1,7})|([a-z]{2,8}));").expect("regex")
    });
    ENTITY
        .replace_all(s, |c: &regex::Captures| {
            let ch = if let Some(h) = c.get(1) {
                u32::from_str_radix(h.as_str(), 16)
                    .ok()
                    .and_then(char::from_u32)
            } else if let Some(d) = c.get(2) {
                d.as_str().parse().ok().and_then(char::from_u32)
            } else {
                match &c[3] {
                    "rsquo" | "lsquo" => Some('\u{2019}'),
                    "ldquo" | "rdquo" => Some('"'),
                    "mdash" => Some('\u{2014}'),
                    "ndash" => Some('\u{2013}'),
                    "hellip" => Some('\u{2026}'),
                    _ => None,
                }
            };
            match ch {
                Some(ch) if !ch.is_control() => ch.to_string(),
                _ => c[0].to_owned(),
            }
        })
        .into_owned()
}

fn looks_like_html(text: &str) -> bool {
    let head: String = text
        .trim_start()
        .chars()
        .take(2000)
        .collect::<String>()
        .to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.contains("<html") || head.contains("<body")
}

/// Pick the format: JSON when the text starts with `{` or `[`, a saved web page when it
/// looks like HTML, otherwise pasted text.
pub fn parse_auto(text: &str) -> Result<Vec<Note>, String> {
    let notes = if text.trim_start().starts_with(['{', '[']) {
        parse_openreview(text)?
    } else if looks_like_html(text) {
        parse_text(&html_to_text(text))
    } else {
        parse_text(text)
    };
    Ok(group_duplicates(notes))
}

fn word_set(s: &str) -> std::collections::BTreeSet<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Near-identical points raised by different reviewers become one note whose reviewer
/// is `Reviewer 1, Reviewer 2`, so one reply answers all of them. Points count as the
/// same when their word sets overlap by at least 80% (Jaccard) and have 5+ words; a
/// reviewer's own points are never merged with each other.
fn group_duplicates(notes: Vec<Note>) -> Vec<Note> {
    let mut out: Vec<(Note, std::collections::BTreeSet<String>)> = Vec::new();
    for n in notes {
        let words = word_set(&n.text);
        let rev = n.reviewer.clone().unwrap_or_default();
        let hit = (words.len() >= 5).then(|| {
            out.iter().position(|(o, ow)| {
                let orev = o.reviewer.as_deref().unwrap_or_default();
                if orev.split(", ").any(|r| r == rev) {
                    return false;
                }
                let inter = words.intersection(ow).count();
                let union = words.len() + ow.len() - inter;
                inter * 5 >= union * 4
            })
        });
        if let Some(Some(i)) = hit {
            let (o, _) = &mut out[i];
            o.reviewer = Some(format!(
                "{}, {rev}",
                o.reviewer.as_deref().unwrap_or_default()
            ));
            o.mandatory |= n.mandatory;
        } else {
            out.push((n, words));
        }
    }
    out.into_iter().map(|(n, _)| n).collect()
}
