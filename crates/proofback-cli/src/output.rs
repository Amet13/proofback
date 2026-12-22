//! Terminal output helpers.

use std::io::IsTerminal;

use proofback_model::{Confidence, Item, OUTPUT_SCHEMA_VERSION, Origin, Status};

/// Add the top-level fields every `--json` object carries (Interop v1, `docs/interop.md`):
/// `tool`, `version` and `schema_version`. Existing fields are kept as they are.
pub fn envelope(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(mut map) => {
            map.insert("tool".into(), "proofback".into());
            map.insert("version".into(), env!("CARGO_PKG_VERSION").into());
            map.insert("schema_version".into(), OUTPUT_SCHEMA_VERSION.into());
            serde_json::Value::Object(map)
        }
        other => other,
    }
}

/// Write to stdout for the crate's `print!` and `println!` (see `main.rs`).
///
/// When the reader has gone away (`proofback list | head -1`), the process ends
/// quietly with exit code 0, as it would by `SIGPIPE` in a C tool: nothing more can
/// reach the reader, and files are only ever replaced atomically, so stopping here
/// leaves no half-written state. Any other write error (a full disk, say) is reported
/// with exit code 3, like other I/O failures.
pub fn write_stdout(args: std::fmt::Arguments<'_>) {
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    // Flush too, so a partial line is not left for the exit-time flush, which
    // ignores errors.
    if let Err(e) = out.write_fmt(args).and_then(|()| out.flush()) {
        stdout_failed(&e);
    }
}

fn stdout_failed(e: &std::io::Error) -> ! {
    if e.kind() == std::io::ErrorKind::BrokenPipe {
        std::process::exit(0);
    }
    eprintln!("proofback: cannot write to standard output: {e}");
    std::process::exit(3);
}

/// Pretty-print any serialisable value as JSON (these types cannot fail to serialise).
pub fn pretty_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value).expect("json")
}

/// Print a `--json` result: pretty-printed, with the [`envelope`] fields.
pub fn print_json<T: serde::Serialize>(value: &T) {
    let v = envelope(serde_json::to_value(value).expect("json"));
    println!("{}", pretty_json(&v));
}

/// Whether to use colour on stdout.
pub fn color_enabled(choice: &str) -> bool {
    match choice {
        "always" => true,
        "never" => false,
        _ => std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
    }
}

pub struct Style {
    pub on: bool,
}

impl Style {
    fn wrap(&self, code: &str, s: &str) -> String {
        if self.on {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_owned()
        }
    }

    pub fn dim(&self, s: &str) -> String {
        self.wrap("2", s)
    }

    pub fn bold(&self, s: &str) -> String {
        self.wrap("1", s)
    }

    pub fn confidence(&self, c: Confidence) -> String {
        let code = match c {
            Confidence::Exact => "32",
            Confidence::Line => "33",
            Confidence::Region => "36",
            Confidence::Page => "31",
        };
        self.wrap(code, c.as_str())
    }

    pub fn status(&self, s: Status) -> String {
        let code = match s {
            Status::Open => "1",
            Status::Done => "32",
            Status::Wontfix | Status::Duplicate => "2",
            Status::Discuss => "35",
        };
        self.wrap(code, s.as_str())
    }
}

/// Location column for tables.
pub fn location(it: &Item) -> String {
    match &it.target {
        Some(t) if t.end_line != t.line => format!(
            "{}:{}:{}-{}:{}",
            t.file, t.line, t.column, t.end_line, t.end_column
        ),
        Some(t) if t.end_column != t.column => format!(
            "{}:{}:{}-{}",
            t.file,
            t.line,
            t.column,
            t.end_column.saturating_sub(1).max(t.column)
        ),
        Some(t) => format!("{}:{}:{}", t.file, t.line, t.column),
        None => match &it.origin {
            Origin::Pdf { page, .. } => format!("p. {page}"),
            Origin::Notes { page: Some(p), .. } => format!("p. {p}"),
            _ => "unlocated".into(),
        },
    }
}

/// One-line note text with control characters removed, truncated for tables.
pub fn note(it: &Item, width: usize) -> String {
    let s = if it.body.trim().is_empty() {
        match &it.origin {
            Origin::Pdf { marked_text, .. } if !marked_text.is_empty() => {
                format!("(on \"{}\")", marked_text.trim())
            }
            _ => "(no note)".to_owned(),
        }
    } else {
        it.body.clone()
    };
    let clean: String = s
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if clean.chars().count() > width {
        let mut t: String = clean.chars().take(width.saturating_sub(1)).collect();
        t.push('…');
        t
    } else {
        clean
    }
}

/// Render items as an aligned table.
pub fn table(items: &[&Item], style: &Style) -> String {
    if items.is_empty() {
        return String::new();
    }
    let rows: Vec<[String; 6]> = items
        .iter()
        .map(|it| {
            [
                it.id.to_string(),
                location(it),
                it.kind.as_str().to_owned(),
                note(it, 48),
                it.anchor.confidence.as_str().to_owned(),
                it.status.as_str().to_owned(),
            ]
        })
        .collect();
    let headers = ["id", "where", "kind", "note", "anchor", "status"];
    let mut widths = headers.map(str::len);
    for r in &rows {
        for (w, c) in widths.iter_mut().zip(r.iter()) {
            *w = (*w).max(c.chars().count());
        }
    }
    let pad = |s: &str, w: usize| format!("{s}{}", " ".repeat(w.saturating_sub(s.chars().count())));
    let mut out = String::new();
    let head: Vec<String> = headers.iter().zip(widths).map(|(h, w)| pad(h, w)).collect();
    out.push_str(&style.dim(head.join("  ").trim_end()));
    out.push('\n');
    for (r, it) in rows.iter().zip(items) {
        let cells = [
            pad(&r[0], widths[0]),
            pad(&r[1], widths[1]),
            pad(&r[2], widths[2]),
            pad(&r[3], widths[3]),
            format!(
                "{}{}",
                style.confidence(it.anchor.confidence),
                " ".repeat(widths[4].saturating_sub(r[4].len()))
            ),
            style.status(it.status),
        ];
        out.push_str(cells.join("  ").trim_end());
        out.push('\n');
    }
    out
}

/// What `doctor` says when there is no SyncTeX file. The browser app shows the same
/// advice (`site/app/index.html`, `#synctex-notice`); the numbers are the text-only
/// row of the accuracy table in `docs/reference.md`.
pub const SYNCTEX_ADVICE: &str = "no SyncTeX file found, so import runs in text-only mode \
(on marks placed at random in real papers: exact words 95.8%; a phrase the paper repeats can fall back to the page). \
Build with `latexmk -pdf -synctex=1 main.tex`, or on Overleaf download output.synctex.gz from \
Logs and output files > Other logs and files. \
See https://github.com/Amet13/proofback#without-synctex-and-on-overleaf";
