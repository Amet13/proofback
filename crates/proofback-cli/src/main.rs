//! `proofback`: map reviewer feedback on a PDF to the exact line of your LaTeX
//! source, track what you did about it, and send the answers back.

// Every module prints through these, not the standard macros: `std`'s `print!` and
// `println!` panic when stdout is closed, so `proofback list | head -1` used to end
// in a panic (exit 101). They are defined before the modules so they shadow the
// prelude macros everywhere in the crate.
macro_rules! print {
    ($($arg:tt)*) => {
        $crate::output::write_stdout(::std::format_args!($($arg)*))
    };
}

macro_rules! println {
    () => {
        $crate::output::write_stdout(::std::format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::output::write_stdout(::std::format_args!("{}\n", ::std::format_args!($($arg)*)))
    };
}

mod commands;
mod docx_cmd;
mod extract;
mod git;
mod locate_cmd;
mod mandatory;
mod notes_cmd;
mod output;
mod promises;
mod triage;
mod typst_cmd;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(name = "proofback", version, about = "Every margin note, back in your source.", long_about = None)]
pub struct Cli {
    /// Project directory (default: search upwards from the current directory).
    #[arg(long, global = true, value_name = "DIR")]
    pub project: Option<PathBuf>,
    /// Colour output.
    #[arg(long, global = true, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,
    /// Print less.
    #[arg(long, short, global = true)]
    pub quiet: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create .proofback/ in the project directory.
    Init {
        /// Main LaTeX file (guessed when omitted).
        #[arg(long)]
        main: Option<String>,
    },
    /// Import a review: an annotated PDF, a notes file, or (with --ai) a photo of handwritten marks.
    Import(ImportArgs),
    /// List items.
    List(ListArgs),
    /// Show one item with source context.
    Show {
        /// Item id or unique prefix.
        id: String,
        #[arg(long)]
        json: bool,
        /// Lines of source context around the target.
        #[arg(long, default_value_t = 3)]
        context: u32,
    },
    /// Work through items in a keyboard UI.
    Triage {
        /// Include items that are already resolved.
        #[arg(long)]
        all: bool,
    },
    /// Set an item's status and add a reply.
    Resolve {
        id: String,
        /// open, done, wontfix, discuss or duplicate.
        #[arg(long)]
        status: Option<String>,
        /// Your reply to the reviewer.
        #[arg(long)]
        reply: Option<String>,
        /// Mark done although the anchored text is unchanged (a deliberate decision).
        #[arg(long)]
        force: bool,
        #[arg(long)]
        json: bool,
    },
    /// Accept the location of an item structured by an AI model.
    Confirm { id: String },
    /// Ask the configured AI model for a suggested edit (off by default; never applied automatically).
    Suggest {
        id: String,
        /// Agree to send the previewed payload to the AI provider (recorded in the config).
        #[arg(long)]
        consent: bool,
    },
    /// Print a unified diff for replace, delete and insert items.
    Patch {
        /// Item ids (default: every open, exactly located edit item).
        ids: Vec<String>,
    },
    /// Apply the edits to the source files.
    Apply {
        ids: Vec<String>,
        /// Show what would change without writing.
        #[arg(long)]
        dry_run: bool,
        /// Also mark applied items as done.
        #[arg(long)]
        resolve: bool,
    },
    /// Re-anchor items to the current source.
    Sync {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Write the reviewer's PDF back with a reply on every answered note.
    Answer {
        /// Output PDF.
        #[arg(short, long)]
        output: PathBuf,
        /// Round to answer (default: the most recent PDF round).
        #[arg(long)]
        round: Option<String>,
        /// The PDF the reviewer annotated (default: the file recorded at import).
        #[arg(long)]
        pdf: Option<PathBuf>,
    },
    /// Write a response letter.
    Letter {
        #[arg(long, value_enum, default_value_t = LetterFormat::Markdown)]
        format: LetterFormat,
        #[arg(long)]
        round: Option<String>,
        #[arg(long, default_value = "Response to the review")]
        title: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// A PDF with the changes highlighted, inside the project, named in the letter.
        /// overfull makes one: `overfull diff --base <commit of the reviewed draft>`.
        #[arg(long, value_name = "PATH")]
        diff_pdf: Option<PathBuf>,
        /// Rebuttal for a review site: one section per reviewer with a live character
        /// count, points without a reply marked, warnings on stderr. Markdown only.
        #[arg(long)]
        rebuttal: bool,
        /// With --rebuttal: the venue's character limit per reviewer.
        #[arg(long, value_name = "CHARS", requires = "rebuttal", conflicts_with_all = ["max_words", "pages", "venue"])]
        limit: Option<usize>,
        /// With --rebuttal: a word limit per reviewer.
        #[arg(long, value_name = "WORDS", requires = "rebuttal", conflicts_with_all = ["pages", "venue"])]
        max_words: Option<usize>,
        /// With --rebuttal: a page limit per reviewer, estimated at 500 words a page.
        #[arg(
            long,
            value_name = "N",
            requires = "rebuttal",
            conflicts_with = "venue"
        )]
        pages: Option<usize>,
        /// With --rebuttal: a venue's character limit (neurips, icml, iclr, cvpr, iccv, eccv). Check the call for papers.
        #[arg(long, value_name = "NAME", requires = "rebuttal")]
        venue: Option<String>,
    },
    /// Insert comments for items into the source (`% proofback pb_…:` or `\todo{}`).
    Inline {
        ids: Vec<String>,
        /// Use \todo{} from the todonotes package instead of a comment.
        #[arg(long)]
        todo: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Word round trip: export a DOCX with hidden source anchors for reviewers who use Word.
    Docx {
        #[command(subcommand)]
        cmd: DocxCmd,
    },
    /// Write SARIF 2.1.0 for GitHub code scanning.
    Sarif {
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Counts by round, status, file and reviewer, and replies that no longer match the
    /// source. With `--fail-on`, a CI gate for unanswered points.
    #[command(visible_alias = "status")]
    Stats {
        #[arg(long)]
        json: bool,
        /// Exit with code 1 when this is true: `open` (points still open or under
        /// discussion), `mandatory` (an open point required by a meta-review), `stale`
        /// (a reply whose source text is lost) or `any`.
        #[arg(long, value_name = "WHAT")]
        fail_on: Vec<String>,
    },
    /// List what you promised in replies ("we will add ...") and whether the source
    /// changed since. With `--fail-on open`, a camera-ready CI gate.
    Promises {
        #[arg(long)]
        json: bool,
        /// Exit with code 1 while a promise is not marked done (`open`).
        #[arg(long, value_name = "WHAT")]
        fail_on: Vec<String>,
        /// Mark all promises of this point done (an ID or unique prefix; repeatable).
        #[arg(long, value_name = "ID")]
        done: Vec<String>,
    },
    /// Check the project setup.
    Doctor {
        #[arg(long)]
        json: bool,
        /// Also list the annotation subtypes in this review PDF and which of them
        /// `import` turns into items.
        #[arg(long, value_name = "FILE")]
        pdf: Option<PathBuf>,
    },
    /// Run the MCP server on stdio (for Claude Code, Codex, Cursor and other agents).
    Mcp,
    /// Print the JSON Schema of round files.
    Schema,
    /// Where a position in the compiled PDF comes from in the source (stateless; no
    /// .proofback/ needed).
    Locate(LocateArgs),
    /// Internal: parse a PDF in an isolated process.
    #[command(name = "__extract", hide = true)]
    Extract { args: Vec<String> },
}

#[derive(Debug, Subcommand)]
pub enum DocxCmd {
    /// Write the document as DOCX; every paragraph carries its source location.
    Export {
        #[arg(short, long)]
        output: PathBuf,
        /// `builtin` (no dependencies) or `pandoc` (higher fidelity; needs pandoc).
        #[arg(long, value_enum, default_value_t = DocxEngine::Builtin)]
        engine: DocxEngine,
        /// Title shown at the top (builtin engine).
        #[arg(long, default_value = "")]
        title: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DocxEngine {
    Builtin,
    Pandoc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LetterFormat {
    Markdown,
    Latex,
}

#[derive(Debug, Args)]
#[allow(clippy::struct_excessive_bools)] // independent command-line flags
pub struct ImportArgs {
    /// Annotated PDF or notes file (with --ai, a photo of handwritten marks).
    pub file: PathBuf,
    /// SyncTeX file of the build the reviewer read (default: found next to the PDF or in the build directory).
    #[arg(long)]
    pub synctex: Option<PathBuf>,
    /// Round name (default: date plus file name).
    #[arg(long)]
    pub round: Option<String>,
    /// Anchor against the sources at this git commit, then carry anchors forward.
    #[arg(long, value_name = "COMMIT")]
    pub at: Option<String>,
    /// Replace reviewer names with "Reviewer N".
    #[arg(long)]
    pub anonymize_authors: bool,
    /// Treat the file as conference reviews: pasted text or `OpenReview` JSON, split into
    /// one item per weakness or question, tagged by reviewer.
    #[arg(long)]
    pub reviews: bool,
    /// Ignore SyncTeX even if present (text-only mode).
    #[arg(long)]
    pub no_synctex: bool,
    /// Use the configured AI model to structure messy notes or read a photo of
    /// handwritten marks (off by default; see `[suggest]` in the config).
    #[arg(long)]
    pub ai: bool,
    /// Agree to send the previewed payload to the AI provider (recorded in the config).
    #[arg(long)]
    pub consent: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct LocateArgs {
    /// The compiled PDF.
    #[arg(long)]
    pub pdf: PathBuf,
    /// Its SyncTeX file. Without it, the locator searches by text alone.
    #[arg(long)]
    pub synctex: Option<PathBuf>,
    /// 1-based page.
    #[arg(long)]
    pub page: Option<u32>,
    /// `x0,y0,x1,y1` in PDF points, origin at the bottom left.
    #[arg(long, value_name = "X0,Y0,X1,Y1", allow_hyphen_values = true)]
    pub rect: Option<String>,
    /// The text at that position.
    #[arg(long)]
    pub text: Option<String>,
    /// Read many queries as JSON Lines (`{"page": 3, "rect": [...], "text": "..."}`)
    /// from standard input; print one JSON result per line.
    #[arg(long)]
    pub stdin: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args, Default)]
pub struct ListArgs {
    #[arg(long)]
    pub round: Option<String>,
    /// Filter by status (repeatable).
    #[arg(long)]
    pub status: Vec<String>,
    /// Filter by source file (prefix match).
    #[arg(long)]
    pub file: Option<String>,
    /// Filter by kind (repeatable).
    #[arg(long)]
    pub kind: Vec<String>,
    #[arg(long, conflicts_with = "md")]
    pub json: bool,
    /// GitHub task list.
    #[arg(long)]
    pub md: bool,
    /// Exit with code 1 when open items remain.
    #[arg(long)]
    pub fail_on_open: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Command::Extract { args } = &cli.command {
        return ExitCode::from(extract::child_main(args) as u8);
    }
    match commands::run(&cli) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("proofback: {e}");
            ExitCode::from(e.exit_code() as u8)
        }
    }
}
