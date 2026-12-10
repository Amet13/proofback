//! The promise ledger: commitments the author made in replies ("we will add the
//! ablation"), so a camera-ready check can tell which of them are still open.
//!
//! Detection is a plain phrase list, no model. Commitments are derived from the
//! stored replies each time; only the "done" marks are saved, in
//! `.proofback/promises.json`.

use std::collections::BTreeSet;

use proofback_anchor::Sources;
use proofback_model::{AnchorState, Item, RoundFile};
use proofback_store::sync::sync_items;
use proofback_store::{Error, Project, Result, write_atomic};
use serde::{Deserialize, Serialize};

const LEADS: &[&str] = &[
    "we will",
    "we'll",
    "we shall",
    "we plan to",
    "we intend to",
    "we are going to",
    "we're going to",
    "we promise to",
    "we commit to",
    "we agree to",
    "we would be happy to",
    "i will",
    "i'll",
];
const FILLERS: &[&str] = &[
    "also",
    "further",
    "definitely",
    "certainly",
    "additionally",
    "gladly",
    "happily",
    "make sure to",
    "be sure to",
    "try to",
    "carefully",
    "clearly",
    "explicitly",
];
const VERBS: &[&str] = &[
    "add",
    "include",
    "clarify",
    "revise",
    "fix",
    "correct",
    "expand",
    "report",
    "provide",
    "release",
    "update",
    "rewrite",
    "move",
    "explain",
    "discuss",
    "run",
    "conduct",
    "extend",
    "improve",
    "cite",
    "mention",
    "elaborate",
    "rephrase",
    "reword",
    "remove",
    "replace",
    "compare",
    "show",
    "describe",
    "change",
    "reorganize",
    "reorganise",
    "polish",
    "strengthen",
    "state",
    "highlight",
    "make",
    "address",
    "incorporate",
    "reflect",
    "tone",
    "define",
    "justify",
    "evaluate",
    "test",
    "check",
    "restructure",
    "shorten",
    "proofread",
];
const PASSIVE_VERBS: &[&str] = &[
    "added",
    "included",
    "clarified",
    "revised",
    "fixed",
    "corrected",
    "expanded",
    "reported",
    "provided",
    "updated",
    "rewritten",
    "moved",
    "explained",
    "discussed",
    "extended",
    "improved",
    "cited",
    "mentioned",
    "removed",
    "replaced",
    "described",
    "changed",
    "stated",
    "made",
    "addressed",
    "incorporated",
    "defined",
];

/// Split text into rough sentences (also at line breaks and bullets).
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut cur = String::new();
        let chars: Vec<char> = line.chars().collect();
        for (k, &c) in chars.iter().enumerate() {
            cur.push(c);
            let ends = matches!(c, '.' | '!' | '?' | ';')
                && chars.get(k + 1).is_none_or(|n| n.is_whitespace());
            if ends {
                out.push(std::mem::take(&mut cur));
            }
        }
        out.push(cur);
    }
    out.into_iter()
        .map(|s| {
            s.trim()
                .trim_start_matches(['-', '*', '•'])
                .trim()
                .to_owned()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn first_word(s: &str) -> &str {
    let w = s.split_whitespace().next().unwrap_or("");
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
}

/// Does `s` (lowercase, curly quotes normalised) hold a commitment?
fn is_promise(s: &str) -> bool {
    for lead in LEADS {
        let mut from = 0;
        while let Some(pos) = s[from..].find(lead) {
            let at = from + pos;
            from = at + lead.len();
            let before_ok = s[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            if !before_ok {
                continue;
            }
            let mut rest = s[from..].trim_start();
            'fill: loop {
                for f in FILLERS {
                    if let Some(r) = rest.strip_prefix(f)
                        && r.chars().next().is_none_or(|c| !c.is_alphanumeric())
                    {
                        rest = r.trim_start();
                        continue 'fill;
                    }
                }
                break;
            }
            if VERBS.contains(&first_word(rest)) {
                return true;
            }
        }
    }
    // "X will be added in the camera-ready"
    if let Some(pos) = s.find("will be ") {
        let rest = &s[pos + 8..];
        if PASSIVE_VERBS.contains(&first_word(rest)) {
            return true;
        }
    }
    false
}

/// Commitments found in a reply body, as the sentences that make them.
pub fn detect(body: &str) -> Vec<String> {
    sentences(body)
        .into_iter()
        .filter(|s| {
            is_promise(
                &s.to_lowercase()
                    .replace(['’', '‘'], "'")
                    .replace(" also ", " "),
            )
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Open,
    /// The source text the point refers to changed since the review. A hint only.
    PossiblyDone,
    Done,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Open => "open",
            State::PossiblyDone => "possibly-done",
            State::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Promise {
    pub id: String,
    pub round: String,
    pub reviewer: Option<String>,
    pub text: String,
    pub reply_at: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub state: State,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Marks {
    #[serde(default)]
    done: BTreeSet<String>,
}

fn marks_path(p: &Project) -> std::path::PathBuf {
    p.state_dir().join("promises.json")
}

fn load_marks(p: &Project) -> Result<Marks> {
    let path = marks_path(p);
    match std::fs::read_to_string(&path) {
        Ok(s) => {
            serde_json::from_str(&s).map_err(|e| Error::Input(format!("{}: {e}", path.display())))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Marks::default()),
        Err(e) => Err(Error::Input(format!("{}: {e}", path.display()))),
    }
}

/// Every commitment in the project, in round and item order.
pub fn collect(rounds: &[RoundFile], sources: &Sources, done: &BTreeSet<String>) -> Vec<Promise> {
    let mut out = Vec::new();
    for r in rounds {
        let mut items: Vec<Item> = r.items.clone();
        sync_items(&mut items, sources);
        for i in &items {
            let id = i.id.to_string();
            for reply in &i.replies {
                for text in detect(&reply.body) {
                    let state = if done.contains(&id) {
                        State::Done
                    } else if i.target.is_some() && i.anchor.state == AnchorState::Changed {
                        State::PossiblyDone
                    } else {
                        State::Open
                    };
                    out.push(Promise {
                        id: id.clone(),
                        round: r.round.name.clone(),
                        reviewer: i.author.clone(),
                        text,
                        reply_at: reply.at.clone(),
                        file: i.target.as_ref().map(|t| t.file.clone()),
                        line: i.target.as_ref().map(|t| t.line),
                        state,
                    });
                }
            }
        }
    }
    out
}

/// `proofback promises`: list commitments; `--done ID` closes a point's commitments.
pub fn run(p: &Project, json: bool, fail_on: &[String], done_ids: &[String]) -> Result<u8> {
    let mut gate_open = false;
    for w in fail_on {
        match w.as_str() {
            "open" => gate_open = true,
            _ => {
                return Err(Error::Usage(format!("unknown --fail-on {w:?}: use open")));
            }
        }
    }
    let rounds = p.rounds()?;
    let mut marks = load_marks(p)?;
    if !done_ids.is_empty() {
        for q in done_ids {
            let (_, item) = p.find_item(&rounds, q)?;
            marks.done.insert(item.id.to_string());
        }
        let mut s = serde_json::to_string_pretty(&marks).expect("json");
        s.push('\n');
        write_atomic(&marks_path(p), s.as_bytes())?;
    }
    let (sources, _) = p.load_sources()?;
    let list = collect(&rounds, &sources, &marks.done);
    let count = |s: State| list.iter().filter(|x| x.state == s).count();
    let (open, maybe, done) = (
        count(State::Open),
        count(State::PossiblyDone),
        count(State::Done),
    );
    // Possibly-done never closes a promise by itself.
    let failed = gate_open && open + maybe > 0;
    if json {
        crate::output::print_json(&serde_json::json!({
            "open": open,
            "possibly_done": maybe,
            "done": done,
            "promises": list,
        }));
        return Ok(u8::from(failed));
    }
    for x in &list {
        let at = match (&x.file, x.line) {
            (Some(f), Some(l)) => format!(" {f}:{l}"),
            _ => String::new(),
        };
        println!(
            "[{}] {} {}{}: {}",
            x.state.as_str(),
            &x.id[..x.id.len().min(8)],
            x.reviewer.as_deref().unwrap_or("(unknown)"),
            at,
            x.text
        );
    }
    println!("{open} open, {maybe} possibly done, {done} done");
    if failed {
        eprintln!("{} promise(s) are not done yet", open + maybe);
    }
    Ok(u8::from(failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_phrasings() {
        for s in [
            "We will add the ablation on X in the camera-ready.",
            "We'll clarify Section 3.",
            "We also plan to expand the related work.",
            "We will definitely include the missing baseline.",
            "We’ll fix the typo in Eq. 4.",
            "The limitation will be added to Section 6.",
            "We promise to release the code.",
            "- We will make sure to report variance.",
        ] {
            assert_eq!(detect(s).len(), 1, "{s}");
        }
    }

    #[test]
    fn ignores_non_commitments() {
        for s in [
            "We already added the ablation in Table 2.",
            "We will see in Section 4 that the method works.",
            "As shown, the overwill add nothing.",
            "Thank you for the review.",
            "This was added in the submission.",
        ] {
            assert!(detect(s).is_empty(), "{s}");
        }
    }

    #[test]
    fn splits_sentences() {
        let t = "Thanks. We will add X. We will clarify Y; we will fix Z.\n- We'll include W";
        assert_eq!(detect(t).len(), 4);
    }
}
