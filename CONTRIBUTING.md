# Contributing

Thanks for helping. proofback is maintained by one person, so small, focused pull
requests with tests get merged fastest. Please read the
[Code of Conduct](CODE_OF_CONDUCT.md); security reports go through
[SECURITY.md](SECURITY.md), never a public issue.

## Setup

You need Rust 1.92 or later (`rustup`). Node is only needed for the website checks.

```bash
git clone https://github.com/Amet13/proofback && cd proofback
cargo xtask pdfium                                  # once: pinned PDFium for tests
cargo build
PROOFBACK_REQUIRE_PDFIUM=1 cargo test --workspace   # tests and accuracy gates
```

No local toolchain? Open the repository in a dev container (VS Code "Reopen in
Container", or GitHub Codespaces); it installs Rust 1.92, fetches PDFium and builds.

Before you push, run what CI runs:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
PROOFBACK_REQUIRE_PDFIUM=1 cargo test --workspace
python3 -m unittest discover -s .github/tests
```

Website and browser app (`site/`): `cd tools && npm ci && npx playwright install chromium && npm run check`.

## Where things live

The layout is in the [README](README.md#development) and [AGENTS.md](AGENTS.md); the
commands and matching rules are in [docs/reference.md](docs/reference.md).
`crates/proofback-cli` is the binary, `crates/proofback-anchor` finds the source
location, `fixtures/` holds LaTeX and Typst projects with built PDFs.

## The most useful contribution: a fixture

If proofback anchored a mark to the wrong place, or said "page only" where a human
could find the line, send a small project that reproduces it: the `.tex` sources, the
annotated PDF and the `.synctex.gz`, with the expected file, line and characters.
Remove anything private from the PDF first. See `fixtures/generate.py` for how the
existing ones are built.

## Rules for changes

- Never relax the accuracy gates in `crates/proofback-corpus/tests/accuracy.rs` to make
  a change pass. When unsure, lower the confidence; never invent it.
- Treat PDFs, SyncTeX, DOCX, notes and reviewer text as untrusted: keep reads bounded
  and inside the project root.
- No network access in the core and no telemetry.
- Keep the 1.x interface ([docs/stability.md](docs/stability.md)) additive-only.
- Add a line to `CHANGELOG.md` under `## Unreleased` for user-visible changes.
  Releases are automatic; never tag or publish by hand.
- Use plain English in user-facing text.
