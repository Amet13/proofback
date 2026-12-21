use super::*;

fn sources() -> Sources {
    Sources::new([
        (
            "main.tex".to_owned(),
            "\\documentclass{report}\n\\begin{document}\n\\chapter{Intro}\nWe study robust thresholds.\n\n\\input{ch2}\n\\appendix\n\\chapter{Extra}\nMore.\n\\end{document}\n".to_owned(),
        ),
        (
            "ch2.tex".to_owned(),
            "\\chapter{Method}\n\\section{Setup}\nThe state of the art is weak.\n\nSecond paragraph here.\n\n\\section*{Unnumbered}\n\\section{Estimating the threshold}\nThe estimator is strong under noise.\nThe estimator is strong again.\n".to_owned(),
        ),
    ])
}

fn ctx(s: &Sources) -> Context<'_> {
    Context {
        sources: s,
        synctex: None,
        project_root: std::path::Path::new("/p"),
        main: "main.tex",
    }
}

#[test]
fn parses_references_and_changes() {
    let notes = parse(
        "Dear author,\n\n- p. 12, para 2: unclear\n- §2.1: 'state of the art' -> 'current'\n- Section 2.2: why this threshold?\n  (it seems arbitrary)\n- Delete \"Second paragraph here\"\n3. insert \"carefully\" after \"We study\"\n> quoted email line\n",
    );
    assert_eq!(notes.len(), 6, "{notes:#?}");
    assert_eq!(notes[1].page, Some(12));
    assert_eq!(notes[1].paragraph, Some(2));
    assert_eq!(notes[2].section.as_deref(), Some("2.1"));
    assert_eq!(notes[2].quote.as_deref(), Some("state of the art"));
    assert_eq!(notes[2].replacement.as_deref(), Some("current"));
    assert!(notes[3].text.contains("arbitrary"), "continuation joined");
    assert!(notes[4].delete);
    assert_eq!(notes[5].insert.as_deref(), Some("carefully"));
    assert_eq!(notes[5].quote.as_deref(), Some("We study"));
}

#[test]
fn section_numbering_follows_inputs_and_appendix() {
    let s = sources();
    let h = headings(&s, "main.tex");
    let nums: Vec<&str> = h.iter().map(|h| h.number.as_str()).collect();
    assert_eq!(nums, ["1", "2", "2.1", "2.2", "A"]);
    assert_eq!(h[3].title, "Estimating the threshold");
}

#[test]
fn locates_quotes_sections_and_paragraphs() {
    let s = sources();
    let notes = parse(
        "- §2.1: 'state of the art' -> 'current'\n- Section 2.2: why?\n- Section 2.1, para 2: too long\n- 'strong under noise' is vague\n- 'The estimator is strong' twice\n- p. 3: something\n",
    );
    let items = locate(&notes, &ctx(&s), "r", false);
    assert_eq!(items[0].kind, Kind::Replace);
    assert_eq!(items[0].anchor.confidence, Confidence::Exact);
    assert_eq!(
        items[0].target.as_ref().unwrap().quote.exact,
        "state of the art"
    );
    assert_eq!(
        items[0]
            .suggestion
            .as_ref()
            .unwrap()
            .replace_with
            .as_deref(),
        Some("current")
    );
    assert_eq!(items[1].anchor.confidence, Confidence::Region);
    assert!(
        items[1]
            .target
            .as_ref()
            .unwrap()
            .quote
            .exact
            .starts_with("\\section{Estimating")
    );
    assert_eq!(items[2].anchor.confidence, Confidence::Line);
    assert_eq!(
        items[2].target.as_ref().unwrap().quote.exact,
        "Second paragraph here."
    );
    assert_eq!(items[3].anchor.confidence, Confidence::Exact);
    // Ambiguous quotes are never guessed.
    assert_eq!(items[4].anchor.confidence, Confidence::Page);
    assert!(items[4].target.is_none());
    // Page without SyncTeX stays page-level.
    assert_eq!(items[5].anchor.confidence, Confidence::Page);
}

#[test]
fn insertion_points_and_ai_cap() {
    let s = sources();
    let notes = parse("insert \"carefully\" after \"We study\"\n");
    let items = locate(&notes, &ctx(&s), "r", false);
    assert_eq!(items[0].kind, Kind::Insert);
    let t = items[0].target.as_ref().unwrap();
    assert_eq!(t.range.start, t.range.end);
    assert_eq!(
        &s.get("main.tex").unwrap().text[..t.range.start]
            .trim_end()
            .rsplit('\n')
            .next()
            .unwrap(),
        &"We study"
    );
    let items = locate(&notes, &ctx(&s), "r", true);
    assert_eq!(items[0].anchor.confidence, Confidence::Page);
    assert_eq!(items[0].anchor.pending, Some(Confidence::Exact));
}

#[test]
fn structured_input_is_validated() {
    let json = r#"[{"line": 1, "text": "x", "page": 0, "section": "1;rm", "quote": "  "}, {"line": 2, "text": "y", "paragraph": 2}]"#;
    let n = parse_structured(json).unwrap();
    assert_eq!(n[0].page, None);
    assert_eq!(n[0].section, None);
    assert_eq!(n[0].quote, None);
    assert_eq!(n[1].paragraph, Some(2));
    assert!(parse_structured("not json").is_err());
}

#[test]
fn splits_pasted_reviews_per_reviewer() {
    let text = "Reviewer 1\nSummary:\nA paper about thresholds.\nStrengths:\n- clear\nWeaknesses:\n1. The 'state of the art' claim is unsupported.\n2. No ablation.\n   Please add one.\nQuestions:\n- Why this threshold?\n\nReviewer B\nWeaknesses\nW1: Too long.\n";
    let notes = parse_reviews(text).expect("parse");
    let got: Vec<(&str, &str)> = notes
        .iter()
        .map(|n| (n.reviewer.as_deref().unwrap(), n.text.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("Reviewer 1", "The 'state of the art' claim is unsupported."),
            ("Reviewer 1", "No ablation. Please add one."),
            ("Reviewer 1", "Why this threshold?"),
            ("Reviewer B", "Too long."),
        ]
    );
    assert_eq!(notes[0].quote.as_deref(), Some("state of the art"));
}

#[test]
fn meta_review_required_changes_are_mandatory() {
    let text = "Reviewer 1\nWeaknesses:\n- No ablation.\n\nMeta-review\nDecision: accept with conditions.\nRequired changes:\n- Add the limitation discussion.\n- Fix the baseline table.\nSuggestions:\n- Consider a shorter title.\n";
    let notes = parse_reviews(text).expect("parse");
    let got: Vec<(&str, &str, bool)> = notes
        .iter()
        .map(|n| (n.reviewer.as_deref().unwrap(), n.text.as_str(), n.mandatory))
        .collect();
    assert_eq!(
        got,
        [
            ("Reviewer 1", "No ablation.", false),
            ("Meta-review", "Add the limitation discussion.", true),
            ("Meta-review", "Fix the baseline table.", true),
            ("Meta-review", "Consider a shorter title.", false),
        ]
    );
    // HotCRP style: one heading per line, text on the same line.
    let notes = parse_reviews(
        "Area chair decision\nConditions for acceptance: Add the ethics statement.\n",
    )
    .expect("parse");
    assert_eq!(notes.len(), 1);
    assert!(notes[0].mandatory);
    // Without a meta-review nothing is mandatory.
    assert!(
        parse_reviews("Reviewer 1\nWeaknesses:\n- x\n")
            .unwrap()
            .iter()
            .all(|n| !n.mandatory)
    );
}

#[test]
fn unlabelled_review_text_is_all_points() {
    let notes = parse_review_text("- First.\n- Second?\n");
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].reviewer.as_deref(), Some("Reviewer 1"));
}

#[test]
fn reads_openreview_json_and_skips_other_notes() {
    let json = r#"{"notes":[
      {"signatures":["ICLR.cc/2026/Conference/Submission1/Reviewer_Ab12"],
       "content":{"summary":{"value":"s"},"weaknesses":{"value":"- No baseline.\n- Unclear."},"questions":{"value":"Why?"}}},
      {"signatures":["ICLR.cc/2026/Conference/Submission1/Authors"],"content":{"comment":{"value":"thanks"}}}]}"#;
    let notes = parse_reviews(json).expect("parse");
    assert_eq!(notes.len(), 3);
    assert!(
        notes
            .iter()
            .all(|n| n.reviewer.as_deref() == Some("Reviewer Ab12"))
    );
    assert!(parse_reviews("{\"x\":1}").is_err());
}

#[test]
fn imported_reviews_carry_the_reviewer_as_author() {
    let s = sources();
    let notes = parse_review_text("Reviewer 2\nWeaknesses:\n- 'strong under noise' is vague\n");
    let items = locate(&notes, &ctx(&s), "r", false);
    assert_eq!(items[0].author.as_deref(), Some("Reviewer 2"));
}

#[test]
fn imports_a_saved_review_page() {
    let html = "<!DOCTYPE html><html><head><style>p{}</style><script>var x='<p>no</p>';</script></head><body><h3>Reviewer 1</h3><h4>Weaknesses:</h4><ul><li>The baseline &amp; setup is weak.</li><li>No ablation.</li></ul><h4>Strengths:</h4><p>Clear writing.</p></body></html>";
    let notes = parse_reviews(html).expect("parse");
    assert_eq!(notes.len(), 2, "{notes:#?}");
    assert!(
        notes.iter().any(|n| n.text.contains("baseline & setup")),
        "{notes:#?}"
    );
    assert!(
        notes
            .iter()
            .all(|n| !n.text.contains("no</p>") && !n.text.contains('<'))
    );
}

mod fuzz {
    use proptest::prelude::*;

    proptest! {
        /// Arbitrary text, including odd Unicode and control characters, never panics.
        #[test]
        fn parse_never_panics(text in "\\PC{0,400}") {
            let notes = crate::parse(&text);
            prop_assert!(notes.len() <= 20_000);
        }

        #[test]
        fn parse_structured_never_panics(json in "\\PC{0,300}") {
            let _ = crate::parse_structured(&json);
        }
    }
}

#[test]
fn reads_hotcrp_cmt_and_openreview_pasted_headers() {
    let who = |t: &str| -> Vec<(String, String)> {
        parse_reviews(t)
            .expect("parse")
            .into_iter()
            .map(|n| (n.reviewer.unwrap(), n.text))
            .collect()
    };
    // HotCRP, with a byte order mark.
    let got = who("\u{feff}Review #12A\nWeaknesses\n- a one\n\nReview #12B\nWeaknesses:\n1. x\n");
    assert_eq!(got[0], ("Reviewer 12A".into(), "a one".into()));
    assert_eq!(got[1], ("Reviewer 12B".into(), "x".into()));
    // CMT headers with a trailing title, and Windows line endings.
    let got = who(
        "Reviewer #2 \u{2013} Comments to the authors\r\n- a\r\nReviewer #3 (Assigned_Reviewer_3)\r\n- c\r\n",
    );
    assert_eq!(got[0].0, "Reviewer 2");
    assert_eq!(got[1], ("Reviewer 3".into(), "c".into()));
    // A pasted OpenReview page.
    let got = who("Official Review of Submission123 by Reviewer aBcD\nWeaknesses:\n- one\n");
    assert_eq!(got, [("Reviewer aBcD".into(), "one".into())]);
    // A score line does not run into the last question.
    let got = who("Review 1\nQuestions:\n- q1\nOverall score: 5\n");
    assert_eq!(got, [("Reviewer 1".into(), "q1".into())]);
}

#[test]
fn placeholder_answers_are_not_points() {
    let got = parse_reviews(
        "Review 1\r\nWeaknesses\r\n- Missing ablation.\r\nLimitations\r\nNone.\r\nQuestions\r\n- N/A\r\n- Why \u{3bb}=0.1? \u{6570}\u{636e}\r\n",
    )
    .expect("parse");
    let texts: Vec<_> = got.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(
        texts,
        ["Missing ablation.", "Why \u{3bb}=0.1? \u{6570}\u{636e}"]
    );
}

#[test]
fn groups_same_point_from_two_reviewers() {
    let text = "Reviewer 1\nWeaknesses:\n- No baseline comparison against the strongest prior method.\n- Notation is unclear.\n\nReviewer 2\nWeaknesses:\n- No baseline comparison against the strongest prior method!\n- Too long.\n";
    let notes = parse_reviews(text).expect("parse");
    assert_eq!(notes.len(), 3);
    assert_eq!(notes[0].reviewer.as_deref(), Some("Reviewer 1, Reviewer 2"));
    assert_eq!(notes[1].reviewer.as_deref(), Some("Reviewer 1"));
    assert_eq!(notes[2].reviewer.as_deref(), Some("Reviewer 2"));
}
