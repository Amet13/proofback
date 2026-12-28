//! Output formats: Markdown checklist, response letter, SARIF and the answered PDF.

use std::fmt::Write as _;

use proofback_model::{Item, Origin, Status};
use proofback_pdf::{AnnotationSpec, Limits, read_annotations, strip_metadata, write_annotations};

/// GitHub task list, one line per item.
pub fn markdown_checklist(items: &[&Item]) -> String {
    let mut out = String::new();
    for it in items {
        let done = if matches!(
            it.status,
            Status::Done | Status::Wontfix | Status::Duplicate
        ) {
            "x"
        } else {
            " "
        };
        let loc = it.target.as_ref().map_or_else(
            || page_of(it).map_or_else(|| "unlocated".into(), |p| format!("p. {p}")),
            |t| format!("{}:{}", t.file, t.line),
        );
        let body = if it.body.is_empty() {
            "(no note)".to_owned()
        } else {
            one_line(&it.body)
        };
        let _ = writeln!(
            out,
            "- [{done}] `{}` **{}** `{loc}`: {} _({})_",
            it.id,
            it.kind.as_str(),
            md_escape(&body),
            it.status.as_str()
        );
    }
    out
}

fn page_of(it: &Item) -> Option<u32> {
    match &it.origin {
        Origin::Pdf { page, .. } => Some(*page),
        Origin::Notes { page, .. } => *page,
        Origin::Docx { .. } => None,
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn md_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// Letter formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LetterFormat {
    Markdown,
    Latex,
}

/// A response letter: every item quoted, with status, replies and location.
pub fn letter(items: &[&Item], title: &str, format: LetterFormat) -> String {
    letter_with_diff(items, title, format, None)
}

/// [`letter`] that also names a PDF with the changes highlighted (for example from
/// `overfull diff`). `diff_pdf` is the path the reader should open, relative to the
/// project root.
pub fn letter_with_diff(
    items: &[&Item],
    title: &str,
    format: LetterFormat,
    diff_pdf: Option<&str>,
) -> String {
    match format {
        LetterFormat::Markdown => letter_md(items, title, diff_pdf),
        LetterFormat::Latex => letter_tex(items, title, diff_pdf),
    }
}

/// Start of the sentence that names the changes PDF.
const DIFF_PDF_SENTENCE: &str = "The PDF with highlighted changes is";

/// Words that fit on one page of a typical single-column rebuttal PDF (an estimate).
pub const WORDS_PER_PAGE: usize = 500;

/// A venue's limit on one reviewer's response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebuttalLimit {
    Chars(usize),
    Words(usize),
    /// A page limit, counted as an estimate of [`WORDS_PER_PAGE`] words per page.
    Pages(usize),
}

impl RebuttalLimit {
    /// Known per-reviewer limits of review sites. Check the venue's call: they change yearly.
    pub fn preset(venue: &str) -> Option<Self> {
        match venue.to_ascii_lowercase().as_str() {
            "neurips" => Some(Self::Chars(10_000)),
            "icml" | "iclr" => Some(Self::Chars(5000)),
            // The computer vision conferences allow a one-page rebuttal PDF.
            "cvpr" | "iccv" | "eccv" => Some(Self::Pages(1)),
            _ => None,
        }
    }

    fn cap(self) -> usize {
        match self {
            Self::Chars(n) | Self::Words(n) => n,
            Self::Pages(n) => n * WORDS_PER_PAGE,
        }
    }

    fn used(self, chars: usize, words: usize) -> usize {
        match self {
            Self::Chars(_) => chars,
            Self::Words(_) | Self::Pages(_) => words,
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Chars(_) => "characters",
            Self::Words(_) => "words",
            Self::Pages(_) => "words (estimated page limit)",
        }
    }
}

/// One reviewer's share of a rebuttal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuttalReviewer {
    pub name: String,
    /// Characters of reply text (what the author pastes into the venue's form).
    pub chars: usize,
    /// Words of reply text.
    pub words: usize,
    pub points: usize,
    /// Points with no reply yet.
    pub unanswered: usize,
}

/// A rebuttal: one section per reviewer, each point quoted briefly with its reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebuttal {
    pub markdown: String,
    pub reviewers: Vec<RebuttalReviewer>,
}

impl Rebuttal {
    /// Warnings about unanswered points and the limit: over it, or past 90%.
    pub fn warnings(&self, limit: Option<RebuttalLimit>) -> Vec<String> {
        let mut w = Vec::new();
        for r in &self.reviewers {
            if r.unanswered > 0 {
                w.push(format!(
                    "{}: {} of {} point(s) have no reply",
                    r.name, r.unanswered, r.points
                ));
            }
            if let Some(lim) = limit {
                let (l, used, unit) = (lim.cap(), lim.used(r.chars, r.words), lim.unit());
                if used > l {
                    w.push(format!(
                        "{}: {used} {unit}, {} over the limit of {l}",
                        r.name,
                        used - l
                    ));
                } else if used * 10 >= l * 9 {
                    w.push(format!(
                        "{}: {used} of {l} {unit}, {} left",
                        r.name,
                        l - used
                    ));
                }
            }
        }
        w
    }
}

/// Group `items` by reviewer (`author`, in first-seen order) and render a rebuttal.
/// Only reply text counts toward the limit. Points with no reply are marked, not dropped.
pub fn rebuttal(items: &[&Item], title: &str, limit: Option<RebuttalLimit>) -> Rebuttal {
    let mut groups: Vec<(String, Vec<&Item>)> = Vec::new();
    for it in items {
        let who = it.author.as_deref().unwrap_or("Reviewer");
        // A point several reviewers raised (`Reviewer 1, Reviewer 2`, or a reviewer and
        // the meta-review) goes to each of them: the reply is posted under every review
        // and counts toward its limit. Other names with a comma ("Doe, Jane") are one
        // person.
        let shared = |n: &str| n.starts_with("Reviewer ") || n == "Meta-review";
        let names: Vec<&str> = if who.split(", ").all(shared) {
            who.split(", ").collect()
        } else {
            vec![who]
        };
        for name in names {
            match groups.iter_mut().find(|(n, _)| n == name) {
                Some((_, v)) => v.push(it),
                None => groups.push((name.to_owned(), vec![it])),
            }
        }
    }
    let mut md = format!("# {}\n\n", md_escape(title));
    let mut reviewers = Vec::new();
    for (name, mut group) in groups {
        // Imported reviews keep the order of the review text.
        group.sort_by_key(|it| match &it.origin {
            Origin::Notes { line, .. } => *line,
            _ => u32::MAX,
        });
        let replies: Vec<String> = group
            .iter()
            .map(|it| {
                it.replies
                    .iter()
                    .map(|r| r.body.trim())
                    .filter(|b| !b.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n")
            })
            .collect();
        let answered: Vec<&String> = replies.iter().filter(|r| !r.is_empty()).collect();
        let chars = answered.iter().map(|r| r.chars().count()).sum::<usize>()
            + 2 * answered.len().saturating_sub(1);
        let words = answered
            .iter()
            .map(|r| r.split_whitespace().count())
            .sum::<usize>();
        let counter = match limit {
            Some(l) => format!("{} of {} {}", l.used(chars, words), l.cap(), l.unit()),
            None => format!("{chars} characters, {words} words"),
        };
        let _ = writeln!(md, "## {} ({counter})\n", md_escape(&name));
        for (n, (it, reply)) in group.iter().zip(&replies).enumerate() {
            let short: String = one_line(&it.body).chars().take(100).collect();
            let ellipsis = if one_line(&it.body).chars().count() > 100 {
                "..."
            } else {
                ""
            };
            let _ = writeln!(md, "**{}.** > {}{ellipsis}\n", n + 1, md_escape(&short));
            if reply.is_empty() {
                let _ = writeln!(md, "_No reply yet._\n");
            } else {
                let _ = writeln!(md, "{}\n", md_escape(reply));
            }
        }
        reviewers.push(RebuttalReviewer {
            name,
            chars,
            words,
            points: replies.len(),
            unanswered: replies.iter().filter(|r| r.is_empty()).count(),
        });
    }
    Rebuttal {
        markdown: md,
        reviewers,
    }
}

fn status_sentence(s: Status) -> &'static str {
    match s {
        Status::Done => "Addressed.",
        Status::Wontfix => "Not changed.",
        Status::Discuss => "Open for discussion.",
        Status::Duplicate => "Duplicate of another comment.",
        Status::Open => "Not yet addressed.",
    }
}

/// Where the quoted text was edited since the review, for items `sync` marked changed.
fn changed_lines(it: &Item) -> Option<String> {
    if it.anchor.state != proofback_model::AnchorState::Changed {
        return None;
    }
    let t = it.target.as_ref()?;
    Some(if t.end_line > t.line {
        format!("{}:{}-{}", t.file, t.line, t.end_line)
    } else {
        format!("{}:{}", t.file, t.line)
    })
}

fn letter_md(items: &[&Item], title: &str, diff_pdf: Option<&str>) -> String {
    let mut out = format!("# {}\n\n", md_escape(title));
    if let Some(f) = diff_pdf {
        let _ = writeln!(out, "{DIFF_PDF_SENTENCE} `{}`.\n", f.replace('`', "'"));
    }
    let mut n = 0;
    for (round, group) in group_by_round(items) {
        let _ = writeln!(out, "## {}\n", md_escape(&round));
        for it in group {
            n += 1;
            let who = it.author.as_deref().unwrap_or("Reviewer");
            let _ = writeln!(out, "### {n}. {} ({})\n", md_escape(who), location(it));
            let quote = if it.body.is_empty() {
                format!("[{}]", it.kind.as_str())
            } else {
                it.body.clone()
            };
            for l in quote.lines() {
                let _ = writeln!(out, "> {}", md_escape(l));
            }
            let _ = writeln!(out, "\n**{}**", status_sentence(it.status));
            for r in &it.replies {
                let _ = writeln!(out, "\n{}", md_escape(&r.body));
            }
            if let Some(c) = &it.resolution.commit {
                let _ = writeln!(out, "\n_Change: commit `{c}`._");
            }
            if let Some(l) = changed_lines(it) {
                let _ = writeln!(out, "\n_Changed in `{}`._", l.replace('`', "'"));
            }
            out.push('\n');
        }
    }
    out
}

fn letter_tex(items: &[&Item], title: &str, diff_pdf: Option<&str>) -> String {
    let mut out = String::from(
        "\\documentclass[11pt]{article}\n\\usepackage[T1]{fontenc}\n\\usepackage{xcolor}\n\\usepackage[margin=2.5cm]{geometry}\n\\newenvironment{reviewer}{\\par\\noindent\\color{gray!60!black}\\itshape}{\\par}\n\\begin{document}\n",
    );
    let _ = writeln!(out, "\\section*{{{}}}", tex_escape(title));
    if let Some(f) = diff_pdf {
        let _ = writeln!(out, "{DIFF_PDF_SENTENCE} \\texttt{{{}}}.\n", tex_escape(f));
    }
    let mut n = 0;
    for (round, group) in group_by_round(items) {
        let _ = writeln!(out, "\\subsection*{{{}}}", tex_escape(&round));
        for it in group {
            n += 1;
            let who = it.author.as_deref().unwrap_or("Reviewer");
            let _ = writeln!(
                out,
                "\\paragraph{{{n}. {} ({})}}",
                tex_escape(who),
                tex_escape(&location(it))
            );
            let quote = if it.body.is_empty() {
                format!("[{}]", it.kind.as_str())
            } else {
                it.body.clone()
            };
            let _ = writeln!(
                out,
                "\\begin{{reviewer}}{}\\end{{reviewer}}",
                tex_escape(&quote)
            );
            let _ = writeln!(out, "\\noindent\\textbf{{{}}}", status_sentence(it.status));
            for r in &it.replies {
                let _ = writeln!(out, "{}\n", tex_escape(&r.body));
            }
            if let Some(c) = &it.resolution.commit {
                let _ = writeln!(
                    out,
                    "\\emph{{Change: commit \\texttt{{{}}}.}}\n",
                    tex_escape(c)
                );
            }
            if let Some(l) = changed_lines(it) {
                let _ = writeln!(
                    out,
                    "\\emph{{Changed in \\texttt{{{}}}.}}\n",
                    tex_escape(&l)
                );
            }
        }
    }
    out.push_str("\\end{document}\n");
    out
}

fn location(it: &Item) -> String {
    let page = page_of(it).map(|p| format!("p. {p}"));
    let src = it.target.as_ref().map(|t| format!("{}:{}", t.file, t.line));
    match (page, src) {
        (Some(p), Some(s)) => format!("{p}, {s}"),
        (Some(p), None) => p,
        (None, Some(s)) => s,
        (None, None) => "general".into(),
    }
}

fn group_by_round<'a>(items: &[&'a Item]) -> Vec<(String, Vec<&'a Item>)> {
    let mut groups: Vec<(String, Vec<&Item>)> = Vec::new();
    for it in items {
        match groups.iter_mut().find(|(r, _)| r == &it.round) {
            Some((_, v)) => v.push(it),
            None => groups.push((it.round.clone(), vec![it])),
        }
    }
    groups
}

/// Escape text for LaTeX, including characters that would run commands.
pub fn tex_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\textbackslash{}"),
            '{' => o.push_str("\\{"),
            '}' => o.push_str("\\}"),
            '$' => o.push_str("\\$"),
            '&' => o.push_str("\\&"),
            '#' => o.push_str("\\#"),
            '%' => o.push_str("\\%"),
            '_' => o.push_str("\\_"),
            '^' => o.push_str("\\textasciicircum{}"),
            '~' => o.push_str("\\textasciitilde{}"),
            '<' => o.push_str("\\textless{}"),
            '>' => o.push_str("\\textgreater{}"),
            '\n' => o.push_str("\\\\\n"),
            c => o.push(c),
        }
    }
    o
}

/// SARIF 2.1.0 log with one result per open item that has a source location.
pub fn sarif(items: &[&Item], version: &str) -> serde_json::Value {
    let results: Vec<serde_json::Value> = items
        .iter()
        .filter(|it| matches!(it.status, Status::Open | Status::Discuss))
        .filter_map(|it| {
            let t = it.target.as_ref()?;
            let text = if it.body.is_empty() { format!("Reviewer marked this text ({})", it.kind.as_str()) } else { it.body.clone() };
            Some(serde_json::json!({
                "ruleId": format!("proofback/{}", it.kind.as_str()),
                "level": if it.is_edit() { "warning" } else { "note" },
                "message": { "text": format!("{} [{}]", text, it.id) },
                "partialFingerprints": { "proofbackItem": it.id.to_string() },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": t.file, "uriBaseId": "%SRCROOT%" },
                        "region": {
                            "startLine": t.line,
                            "startColumn": t.column,
                            "endLine": t.end_line,
                            "endColumn": t.end_column.max(t.column + u32::from(t.end_line == t.line && t.end_column == t.column)),
                        }
                    }
                }]
            }))
        })
        .collect();
    let kinds = [
        "comment",
        "question",
        "delete",
        "insert",
        "replace",
        "highlight",
        "figure",
        "math",
        "general",
    ];
    serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": "proofback",
                "version": version,
                "informationUri": "https://amet13.github.io/proofback/",
                "rules": kinds.iter().map(|k| serde_json::json!({
                    "id": format!("proofback/{k}"),
                    "shortDescription": { "text": format!("Reviewer feedback: {k}") }
                })).collect::<Vec<_>>()
            }},
            "results": results
        }]
    })
}

/// The reviewer's PDF with a reply note on every answered item. The original is not
/// modified; document metadata is stripped from the copy.
pub fn answer_pdf(
    original: &[u8],
    items: &[&Item],
    author: &str,
) -> Result<(Vec<u8>, usize), proofback_pdf::Error> {
    let (_, annots) = read_annotations(original, Limits::default())?;
    let mut specs = Vec::new();
    for it in items {
        let Origin::Pdf {
            page,
            nm,
            rect,
            subtype,
            ..
        } = &it.origin
        else {
            continue;
        };
        let found = annots.iter().find(|a| {
            a.page == *page
                && match nm {
                    Some(nm) => a.nm.as_deref() == Some(nm.as_str()),
                    None => {
                        &a.subtype == subtype
                            && a.rect.iter().zip(rect).all(|(x, y)| (x - y).abs() < 0.6)
                    }
                }
        });
        let Some(a) = found else { continue };
        if it.status == Status::Open && it.replies.is_empty() {
            continue;
        }
        let mut text = format!("{} ({})", status_sentence(it.status), it.status.as_str());
        for r in &it.replies {
            text.push_str("\n\n");
            text.push_str(&r.body);
        }
        if let Some(c) = &it.resolution.commit {
            let _ = write!(text, "\n\nCommit {c}");
        }
        let x = a.rect[2] + 2.0;
        let mut spec =
            AnnotationSpec::new(a.page, "Text", [x, a.rect[3] - 18.0, x + 18.0, a.rect[3]]);
        spec.contents = Some(text);
        spec.author = Some(author.to_owned());
        spec.in_reply_to = Some((a.page, a.index));
        spec.nm = Some(format!("proofback-reply-{}", it.id));
        spec.names.push(("Name".into(), "Comment".into()));
        specs.push(spec);
    }
    let n = specs.len();
    let with = write_annotations(original, &specs)?;
    Ok((strip_metadata(&with)?, n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proofback_model::{
        Anchor, AnchorState, ByteRange, Confidence, ItemId, Kind, Quote, Reply, Target,
    };

    fn item() -> Item {
        Item {
            id: ItemId::derive("r", "x"),
            round: "2026-11-25-supervisor".into(),
            kind: Kind::Question,
            author: Some("Prof. Hale".into()),
            created: None,
            body: "Why 50% & not $x$?".into(),
            suggestion: None,
            target: Some(Target {
                file: "ch/a.tex".into(),
                range: ByteRange { start: 0, end: 4 },
                line: 3,
                column: 1,
                end_line: 3,
                end_column: 5,
                quote: Quote::default(),
            }),
            anchor: Anchor {
                state: AnchorState::Anchored,
                confidence: Confidence::Exact,
                reason: String::new(),
                pending: None,
            },
            origin: Origin::Pdf {
                page: 2,
                subtype: "Text".into(),
                nm: None,
                quads: vec![],
                rect: [0.0; 4],
                marked_text: String::new(),
                color: None,
            },
            status: Status::Done,
            replies: vec![Reply {
                author: "me".into(),
                body: "Chosen by CV_2.".into(),
                at: "t".into(),
            }],
            resolution: proofback_model::Resolution::default(),
            thread: vec![],
        }
    }

    #[test]
    fn checklist_and_letters_escape_untrusted_text() {
        let it = item();
        let md = markdown_checklist(&[&it]);
        assert!(md.starts_with("- [x] `pb_"), "{md}");
        let tex = letter(&[&it], "Response", LetterFormat::Latex);
        assert!(tex.contains("Why 50\\% \\& not \\$x\\$?"), "{tex}");
        assert!(tex.contains("CV\\_2"));
        assert!(tex.contains("p. 2, ch/a.tex:3"));
        let md = letter(&[&it], "Response", LetterFormat::Markdown);
        assert!(md.contains("> Why 50% & not $x$?"));
        assert_eq!(
            tex_escape("\\input{/etc/passwd}"),
            "\\textbackslash{}input\\{/etc/passwd\\}"
        );
    }

    #[test]
    fn rebuttal_gives_a_shared_point_to_each_reviewer() {
        let mut a = item();
        a.author = Some("Reviewer 1, Reviewer 2".into());
        let mut b = item();
        b.author = Some("Doe, Jane".into());
        let r = rebuttal(&[&a, &b], "R", None);
        let names: Vec<&str> = r.reviewers.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Reviewer 1", "Reviewer 2", "Doe, Jane"]);
        assert_eq!(r.reviewers[1].points, 1);

        a.author = Some("Meta-review, Reviewer 1".into());
        let r = rebuttal(&[&a], "R", None);
        let names: Vec<&str> = r.reviewers.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Meta-review", "Reviewer 1"]);
    }

    #[test]
    fn rebuttal_counts_reply_characters_per_reviewer() {
        let mut a = item();
        a.author = Some("Reviewer 1".into());
        a.replies = vec![Reply {
            author: "me".into(),
            body: "We added it.".into(),
            at: "2026-12-09T00:00:00Z".into(),
        }];
        let mut b = item();
        b.author = Some("Reviewer 2".into());
        b.replies.clear();
        let r = rebuttal(&[&a, &b], "R", Some(RebuttalLimit::Chars(13)));
        assert_eq!(r.reviewers[0].chars, 12);
        assert_eq!(r.reviewers[1].unanswered, 1);
        assert!(
            r.markdown.contains("## Reviewer 1 (12 of 13 characters)"),
            "{}",
            r.markdown
        );
        assert!(r.markdown.contains("_No reply yet._"));
        let w = r.warnings(Some(RebuttalLimit::Chars(13)));
        assert!(
            w.iter()
                .any(|x| x.contains("Reviewer 1: 12 of 13 characters, 1 left")),
            "{w:?}"
        );
        assert!(
            w.iter()
                .any(|x| x.contains("Reviewer 2: 1 of 1 point(s) have no reply")),
            "{w:?}"
        );
        assert!(
            rebuttal(&[&a], "R", Some(RebuttalLimit::Chars(5)))
                .warnings(Some(RebuttalLimit::Chars(5)))[0]
                .contains("7 over")
        );
    }

    #[test]
    fn rebuttal_counts_words_and_estimates_pages() {
        let mut a = item();
        a.author = Some("Reviewer 1".into());
        a.replies = vec![Reply {
            author: "me".into(),
            body: "We added the missing ablation.".into(),
            at: "2026-12-09T00:00:00Z".into(),
        }];
        let r = rebuttal(&[&a], "R", Some(RebuttalLimit::Words(5)));
        assert_eq!(r.reviewers[0].words, 5);
        assert!(r.markdown.contains("(5 of 5 words)"), "{}", r.markdown);
        let w = r.warnings(Some(RebuttalLimit::Words(4)));
        assert!(w[0].contains("1 over the limit of 4"), "{w:?}");
        assert_eq!(RebuttalLimit::Pages(2).cap(), 2 * WORDS_PER_PAGE);
        assert_eq!(
            RebuttalLimit::preset("NeurIPS"),
            Some(RebuttalLimit::Chars(10_000))
        );
        assert_eq!(RebuttalLimit::preset("CVPR"), Some(RebuttalLimit::Pages(1)));
        assert_eq!(RebuttalLimit::preset("eccv"), Some(RebuttalLimit::Pages(1)));
        assert_eq!(RebuttalLimit::preset("nowhere"), None);
    }

    #[test]
    fn letters_name_changed_lines_only_for_edited_text() {
        let mut it = item();
        for fmt in [LetterFormat::Markdown, LetterFormat::Latex] {
            assert!(!letter(&[&it], "R", fmt).contains("Changed in"));
        }
        it.anchor.state = AnchorState::Changed;
        it.target.as_mut().unwrap().end_line = 5;
        let md = letter(&[&it], "R", LetterFormat::Markdown);
        assert!(md.contains("_Changed in `ch/a.tex:3-5`._"), "{md}");
        let tex = letter(&[&it], "R", LetterFormat::Latex);
        assert!(tex.contains("Changed in \\texttt{ch/a.tex:3-5}."), "{tex}");
    }

    #[test]
    fn letters_name_the_changes_pdf_only_when_given() {
        let it = item();
        for fmt in [LetterFormat::Markdown, LetterFormat::Latex] {
            assert!(!letter(&[&it], "R", fmt).contains(DIFF_PDF_SENTENCE));
        }
        let md = letter_with_diff(&[&it], "R", LetterFormat::Markdown, Some("build/diff.pdf"));
        assert!(
            md.contains("The PDF with highlighted changes is `build/diff.pdf`."),
            "{md}"
        );
        let tex = letter_with_diff(&[&it], "R", LetterFormat::Latex, Some("out/my_diff.pdf"));
        assert!(
            tex.contains("The PDF with highlighted changes is \\texttt{out/my\\_diff.pdf}."),
            "{tex}"
        );
        assert_eq!(tex.matches(DIFF_PDF_SENTENCE).count(), 1);
    }

    #[test]
    fn sarif_has_locations_for_open_items() {
        let mut it = item();
        it.status = Status::Open;
        let s = sarif(&[&it], "0.1.0");
        assert_eq!(s["version"], "2.1.0");
        assert_eq!(
            s["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["region"]["startLine"],
            3
        );
        it.status = Status::Done;
        assert_eq!(
            sarif(&[&it], "0.1.0")["runs"][0]["results"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
    }
}
