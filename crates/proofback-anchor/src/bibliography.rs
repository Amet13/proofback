//! Marks in the printed bibliography point to the entry they were set from: the words of
//! the mark and around it are matched against each `.bib` entry (or `.bbl` `\bibitem`).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use proofback_model::Target;
use proofback_pdf::MarkedText;
use proofback_tex::fold_str;

use crate::{SourceFile, Sources, make_target};

/// Words that say nothing about which entry a text comes from.
const COMMON: [&str; 8] = ["and", "for", "from", "that", "the", "this", "with", "are"];
/// Distinct words an entry has to share with the mark and its surroundings.
const MIN_WORDS: usize = 3;
/// Weight those words need: a word found in one entry counts 1, in two entries 0.5.
const MIN_SCORE: f64 = 2.0;
/// The best entry has to outweigh the next by this factor; otherwise it stays page only.
const MARGIN: f64 = 1.5;

/// The words of an entry that are printed: the values of these fields.
const PRINTED: [&str; 6] = ["author", "title", "year", "booktitle", "journal", "editor"];

struct Entry<'a> {
    file: &'a str,
    src: &'a SourceFile,
    key: String,
    /// The line that starts the entry.
    start: Range<usize>,
    words: HashSet<String>,
    /// The words of the authors' and editors' names.
    names: HashSet<String>,
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .map(|w| fold_str(w.chars()).chars.into_iter().collect::<String>())
        .filter(|w| w.chars().count() >= 3 && !COMMON.contains(&w.as_str()))
}

/// The values of the given fields of one `.bib` entry.
fn field_values(entry: &str, fields: &[&str]) -> String {
    let mut out = String::new();
    let mut lower = entry.to_ascii_lowercase();
    lower.push(' ');
    for &name in fields {
        for (at, _) in lower.match_indices(name) {
            let before = lower[..at].chars().next_back();
            let after = lower[at + name.len()..].trim_start();
            if before.is_some_and(char::is_alphanumeric) || !after.starts_with('=') {
                continue;
            }
            let value = entry.get(lower.len() - after.len() + 1..).unwrap_or("");
            let mut depth = 0i32;
            let mut quoted = false;
            for c in value.chars() {
                match c {
                    '{' => depth += 1,
                    '}' if depth == 0 => break,
                    '}' => depth -= 1,
                    '"' if depth == 0 => quoted = !quoted,
                    ',' if depth == 0 && !quoted => break,
                    // Accents and braces split a word the PDF prints whole.
                    '\\' => continue,
                    _ => {}
                }
                if !matches!(c, '{' | '}' | '"' | '\'' | '`' | '^') {
                    out.push(c);
                }
            }
            out.push(' ');
        }
    }
    out
}

/// Byte offsets of the lines that start an entry, with the entry's key.
fn starts(text: &str, bbl: bool) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let key = if bbl {
            t.strip_prefix("\\bibitem").and_then(|rest| {
                let open = rest.rfind('{')?;
                Some(rest[open + 1..].split('}').next()?.to_owned())
            })
        } else {
            t.strip_prefix('@')
                .and_then(|rest| rest.split_once('{'))
                .filter(|(kind, _)| {
                    !["string", "comment", "preamble"]
                        .contains(&kind.trim().to_ascii_lowercase().as_str())
                })
                .map(|(_, rest)| rest.split(',').next().unwrap_or("").trim().to_owned())
        };
        if let Some(key) = key.filter(|k| !k.is_empty()) {
            out.push((at, key));
        }
        at += line.len();
    }
    out
}

fn entries(sources: &Sources) -> Vec<Entry<'_>> {
    let mut out = Vec::new();
    for (file, src) in sources.bibliography() {
        let bbl = std::path::Path::new(file)
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("bbl"));
        let found = starts(&src.text, bbl);
        for (i, (at, key)) in found.iter().enumerate() {
            let end = found.get(i + 1).map_or(src.text.len(), |n| n.0);
            let body = &src.text[*at..end];
            // A `.bbl` entry prints its authors first, before the first `\newblock`.
            let (printed, names) = if bbl {
                let printed = body.split_once('\n').map_or("", |b| b.1);
                let names = printed.split("\\newblock").next().unwrap_or("");
                (printed.to_owned(), names.to_owned())
            } else {
                (
                    field_values(body, &PRINTED),
                    field_values(body, &["author", "editor"]),
                )
            };
            let line = body.lines().next().unwrap_or("").trim_end();
            out.push(Entry {
                file,
                src,
                key: key.clone(),
                start: *at..at + line.len(),
                words: words(&printed).collect(),
                names: words(&names).collect(),
            });
        }
    }
    out
}

/// The one entry the marked text comes from, as a target and its citation key.
pub(crate) fn find(sources: &Sources, mark: &MarkedText) -> Option<(Target, String)> {
    let entries = entries(sources);
    let around: HashSet<String> =
        words(&format!("{}{}{}", mark.prefix, mark.text, mark.suffix)).collect();
    let mut in_entries: HashMap<&str, u32> = HashMap::new();
    for e in &entries {
        for w in &e.words {
            *in_entries.entry(w.as_str()).or_default() += 1;
        }
    }
    let mut scored: Vec<(f64, usize, &Entry<'_>)> = entries
        .iter()
        .map(|e| {
            let shared = around.intersection(&e.words);
            let score = shared
                .clone()
                .map(|w| 1.0 / f64::from(in_entries[w.as_str()]))
                .sum();
            (score, shared.count(), e)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let &(score, shared, best) = scored.first()?;
    let next = scored.get(1).map_or(0.0, |s| s.0);
    // Body text shares words with titles; an author's name is what says "bibliography".
    let named = !around.is_disjoint(&best.names);
    (named && shared >= MIN_WORDS && score >= MIN_SCORE && score >= next * MARGIN).then(|| {
        (
            make_target(best.file, best.src, best.start.clone()),
            best.key.clone(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(prefix: &str, text: &str, suffix: &str) -> MarkedText {
        MarkedText {
            start: 0,
            end: 0,
            text: text.into(),
            prefix: prefix.into(),
            suffix: suffix.into(),
        }
    }

    const BIB: &str = "@inproceedings{vaswani,\n  title = {Attention Is All You Need},\n  \
        author = {Vaswani, Ashish and Shazeer, Noam},\n  year = {2017},\n}\n\
        @article{ba,\n  title = \"Layer Normalization\",\n  author = {Ba, Jimmy Lei and Kiros, Jamie},\n  year = 2016,\n}\n";

    #[test]
    fn a_mark_points_to_its_entry() {
        let sources = Sources::default().with_bibliography([("refs.bib".into(), BIB.into())]);
        let (target, key) = find(
            &sources,
            &mark(
                "N. Shazeer. Attention is all you need. In NIPS, ",
                "2017",
                ".",
            ),
        )
        .expect("an entry");
        assert_eq!((key.as_str(), target.line), ("vaswani", 1));
        assert!(find(&sources, &mark("we need more ", "attention", " here")).is_none());
    }

    #[test]
    fn a_bbl_entry_is_found_by_its_bibitem() {
        let bbl = "\\begin{thebibliography}{1}\n\\bibitem[Ba et al.]{ba}\nJimmy Lei Ba, Jamie Kiros.\n\\newblock Layer normalization.\n";
        let sources = Sources::default().with_bibliography([("main.bbl".into(), bbl.into())]);
        let (target, key) =
            find(&sources, &mark("Jamie Kiros. ", "Layer normalization", ".")).expect("an entry");
        assert_eq!((key.as_str(), target.line), ("ba", 2));
    }
}
