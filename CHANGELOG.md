# Changelog

All notable changes to proofback. Versions follow [Semantic Versioning](https://semver.org/);
the JSON schema is versioned separately (`schema_version` in round files).

## Unreleased

### Fixed

- The website's "Page not found" text no longer sits against the edge of the window, and `import --help` says FILE can be a notes file.
- `letter --rebuttal` puts a point that several reviewers raised in each reviewer's section (and the meta-review's) and counts it toward each limit, not in a separate `Reviewer 1, Reviewer 2` section.
- A mark in a long caption or footnote now lands on the marked text instead of the line that closes the argument.
- The response letter lists review points in reading order (notes by line, PDF marks by page and column, DOCX comments and changes by their place in the sources), not in the order of their internal ids.

## 0.6.0 (2026-12-22)

### Added

- Review import groups near-identical points raised by several reviewers into one item (reviewer `Reviewer 1, Reviewer 2`), so one reply answers all of them. A reviewer's own points are never merged.

### Changed

- New website design: the home page shows your source, what the tool says about it and the fix, in white and dark green.
- The accuracy figures lead with real arXiv papers, checked in CI: 97.7% exact with SyncTeX and 95.8% without (#167).

### Fixed

- Without SyncTeX (the usual case for an Overleaf source download), marks that are short, repeated, or split by a citation or macro are now found through the text around them. On 221 random marks in 5 arXiv papers, exact locations went from 64% to 79%.
- A mark in the bibliography now points at its entry in the `.bib` file (or `.bbl` when there is no `.bib`) instead of the page only (#168).
- A SyncTeX file that cannot be parsed no longer stops `import`, `list` or `locate`: proofback warns and matches by text (#165).
- The first `import` in a paper's folder sets up `.proofback/` itself; the README's first command failed with "run `proofback init` first".
- Finding the main file skips a commented-out `\documentclass`, so a notes file no longer wins over the paper.
- A LuaLaTeX `.synctex.gz` no longer fails with "malformed SyncTeX record": LuaTeX writes negative line numbers for nodes it creates, which are now read as "no source line".

## 0.4.0 (2026-12-15)

### Changed

- Docs and site: the pipeline is three tools (paperlock, overfull, proofback). The header strip, cards, footer and README no longer mention the shared hub repository or shipout.

## 0.3.1 (2026-12-15)

### Added

- `list --json` and `import --json` carry a top-level `findings` array in the shared `paper-pipeline/finding/v1` format (tool, rule, severity, message, file, line, column, fix, docs_url), one per item, so paperlock, overfull and shipout read proofback with one parser. See `docs/reference.md`.
- GitHub Action: open review items appear as warning annotations on their source lines in the pull request (input `annotate`, on by default, first 50). `fail-on-open` and SARIF upload were already there.

### Fixed

- `letter --rebuttal --venue neurips` now uses the NeurIPS 2026 per-review limit of 10,000 characters
  (it was 6,000, so valid rebuttals were flagged as over the limit). Source: the NeurIPS 2026 Main
  Track Handbook, "Author Responses". ICML (5,000 per reviewer) is unchanged.
- Imported reviews no longer turn a placeholder answer such as `None.` or `N/A` (for example under
  Limitations) into a point to address.

### Changed

- VS Code extension: marketplace listing metadata (icon, gallery banner, keywords, homepage, bug tracker) and a fuller README, ready for publishing to the VS Code Marketplace and Open VSX.
- Version line: proofback, overfull, paperlock and shipout now share one release cycle and version line. This release is 0.3.1: the version line is 0.3.x, the earlier 1.x numbers are retired, and the git tag `v0.3.0` of the older build of 2026-12-01 is taken (tags are never moved), so proofback skips to 0.3.1 while the other tools ship 0.3.0 (that older build is kept below as "Earlier 0.3.0 build"); nothing changes in behaviour, output or the `schema_version`.
- Internal: the CLI serializes its JSON output through one shared `pretty_json` helper instead of six
  separate `expect("json")` calls. No change in output.
- Site: one design system for all four tool sites (`site/pipeline.shared.css`, shared byte for byte): the same pipeline bar on top, header, sections, terminal, table and pipeline cards, one accent colour per tool, one shared theme choice across the four sites. Changing it needs all four repositories updated together; a check records its hash.

## 1.1.0 (2026-12-11)

### Added

- Meta-reviews: `import --reviews` reads a `Meta-review`, `Area chair` or `Decision` block and
  marks the bullets under `Required changes` / `Conditions for acceptance` headings as mandatory
  points. They sort first in `list` and `letter`, `status` lists the open ones, and
  `status --fail-on mandatory` exits 1 while any is unanswered. The IDs are kept in
  `.proofback/mandatory.json`; the frozen round-file schema is unchanged. Closes #90.
- `proofback promises`: the promise ledger. Finds commitments in your replies ("we will add", "will be clarified", "in the camera-ready"), lists them with reviewer and source location, hints when the source changed (`possibly-done`), `--done <ID>` closes them and `--fail-on open` gates a camera-ready CI job.
- `letter --rebuttal --venue cvpr|iccv|eccv`: the one-page rebuttal limit of the computer vision
  conferences (estimated at 500 words a page).
- `proofback status` lists open points whose quoted source text was edited but that have no
  reply yet (likely addressed, waiting for an answer); `--json` adds `edited_unanswered`.
- `proofback letter` adds "Changed in file:lines" under each note whose quoted text `sync`
  found edited, so the response points to where the draft changed.
- Rebuttal limits: `proofback letter --rebuttal` also takes `--max-words N`, `--pages N`
  (estimated at 500 words a page) and `--venue neurips|icml|iclr` (character presets), and
  every reviewer heading shows the count against the chosen limit.
- `proofback import` also reads a saved OpenReview (or other) review page: `.html`/`.htm`
  files and pasted HTML are turned into text and split per reviewer like pasted reviews.
- Rebuttal workspace (first slice): `proofback import <file> --reviews` splits conference
  reviews, pasted text (`Reviewer 2`, `Weaknesses:`, `Questions:`) or `OpenReview` JSON, into
  one item per point tagged by reviewer, located in the source by quoted text like any note.
  `proofback letter --rebuttal [--limit CHARS]` writes one section per reviewer with a
  character count of the replies, marks points with no reply, and warns on stderr near
  and over the limit. Page limits are not counted yet.
- `proofback status` (alias of `stats`) gains `--fail-on open|stale|any`, a CI gate that
  exits 1 while review points are open or under discussion, or when a reply points at
  source text that no longer exists. `--json` adds `open` and `stale_replies`.

### Changed

- Plainer errors: an unreadable input file now says "no such file; check the path" or "it is a
  folder, not a file" instead of a raw OS error, and `init` warns when the main `.tex` file does
  not exist yet.
- Clearer errors: an unknown `--status` or `--kind` lists the valid values, an unknown item id
  points at `proofback list`, and `doctor` reports a missing PDFium on one line instead of a
  debug dump. `list --kind` with a misspelled kind now fails (exit 2) rather than printing nothing.
- The README and the home page lead with the browser app and link the guide shared with
  overfull, From draft to camera-ready. overfull's `reviewer-flagged-reference` reads
  the open notes in `.proofback/rounds/`; proofback's output is unchanged.

### Fixed

- `import --reviews` reads more real review pastes: a leading byte order mark, CMT headers such as `Reviewer #2 - Comments to the authors`, pasted OpenReview headers (`Official Review of Submission123 by Reviewer aBcD`), and no longer folds an `Overall score:` line into the last point.
- Review import: HotCRP `===== Review #1A =====` and `Reviewer #2 (Score: 3)` headings now split reviewers, `Weaknesses: text` on one line, `**Bold**` headings, en-dash bullets, `(1)` and full-width numbering, numeric HTML entities, and older OpenReview `review` fields are read.

## 1.0.1 (2026-12-07)

### Fixed

- Piping output into a command that stops reading early, such as
  `proofback list | head -1`, no longer ends in a panic (exit code 101): proofback
  stops quietly with exit code 0. Other failures to write standard output, such as a
  full disk, are reported on one line with exit code 3.
- Size limits on input files are enforced while reading, not only before it, so a
  file that grows during an import cannot exceed them.

## 1.0.0 (2026-12-02)

### Stable from 1.0

- proofback follows Semantic Versioning for the interfaces listed in
  `docs/stability.md`: the command line and exit codes, command JSON (output schema
  2), round files (schema 1, frozen for all of 1.x), the locator, the Node package,
  the MCP tools, Interop v1, the release files and `.proofback/config.toml`. A test
  pins both published JSON schemas.
- `SECURITY.md` now holds the threat model and says which versions get security
  fixes: the latest 1.x release.
- The real-world accuracy set (`fixtures/real/`) is still empty; accuracy figures
  come from the synthetic corpus and are labelled that way. A Homebrew tap is not
  planned for now: install with `install.sh`, `install.ps1` or a release archive.

### Faster

- SyncTeX files are parsed about 15% faster: node records are read as bytes instead
  of through UTF-8 strings.
- Matching a marked phrase is 2 to 5 times faster on real text: the aligner stops
  each column once no cheaper match is possible. Results are identical; a test
  compares the new aligner with the old one on random input.
- Normalising sources is about twice as fast for ASCII text.
- On the 322-page reference thesis, the Rust side of a cold import (SyncTeX,
  sources and matching) takes about 85 ms instead of 115 ms; the rest is PDFium.

### Documentation

- `docs/reference.md` replaces the internal plan: commands, exit codes, what
  `import` does with each annotation type, how a mark finds its source, the files in
  `.proofback/`, performance budgets and accuracy. The plan, its audit log and its
  decision log are gone.
- `site/llms.txt` links the reference and the stability page, and its changelog link
  points at `main`.

### Cleanup

- Removed unused parameters and variables in the matcher and the DOCX importer, and
  shared one PDFium loader between the corpus tests.

### Continuous integration

- CI runs only the jobs a commit needs: a documentation-only commit runs none of the
  build and test jobs, the TeX Live fixture rebuild runs when fixtures change (and
  weekly), deterministic fuzzing when the parsers change. Build caches are shared
  from `main`, the fuzz build is cached, and a newer commit cancels an older run.
- Pull requests test on Linux and Windows; macOS tests run after merge on `main` and
  weekly, because macOS runners are often unavailable for 15 minutes at a time.

### Interop with overfull 4.0

- `docs/interop.md` records overfull 4.0's exit code `70` for internal errors
  (`EX_SOFTWARE`); `2` is now a usage error only in both tools. Still Interop v1: a
  new tool-specific code is additive.

### Maintenance

- Dependabot sends one weekly pull request for every ecosystem (GitHub Actions,
  Cargo, npm) instead of up to four, waits 7 days before proposing a new version
  (security updates are not delayed), and still updates Cargo by minor and patch only.
  A test in CI keeps the configuration that way; `docs/releasing.md` describes it.

### Interop with overfull

- `docs/interop.md` §6 records that overfull 3.3.0 fixed its differences O1 and O2,
  and adds O5; the file stays byte-identical in both repositories.
- The agent guide and the agent kit tell agents to run `overfull check --profile arxiv`
  (or the venue's profile) before a source upload and to leave out what its
  `review-records-in-source` rule reports, such as `.proofback/` and `*-answered.pdf`;
  and to import peer reviews with `--anonymize-authors`.
- Release files: `proofback-node.tgz` and its `load()` and `locate()` API are now a
  documented contract (overfull pins the file by URL), and the release workflow checks
  them before publishing (`packaging/check-release-files.py`).

## Earlier 0.3.0 build (2026-12-01)

### Breaking changes

- Command JSON (`--json` and MCP results) is now output schema 2, versioned apart
  from round files: `schema_version` in command output is `2`, while round files on
  disk stay at `1` and need no migration.
- Items in `import`, `list`, `show` and `resolve` JSON (and the MCP `list_items` and
  `get_item` results) carry their location only in the `location` object; the flat
  `file`, `line`, `column`, `end_line` and `page` fields are gone (#26). The VS Code
  extension and the GitHub Action read both shapes.
- `doctor --json` prints one object with `tool`, `version`, `schema_version` and a
  `checks` array instead of a bare array (#25).
- `doctor` exits `1` when a check fails (was `3`); `3` now means only that the
  `--pdf` file could not be read (#25).

### New

- `proofback locate` maps a position in the compiled PDF (page, rectangle, text) to
  the file, line and columns of the source, with the same confidence rules as
  `import`. One query from flags, or many as JSON Lines with `--stdin`. Stateless: no
  `.proofback/` needed. Works without PDFium when each query has text. The same
  `locate` is in the WebAssembly build and the Node package (with TypeScript types).
  Schema: `site/schema/locate-v1.json`.
- Handwritten marks: `Ink` annotations become `comment` items that point at the source
  lines they cover, or the line beside a margin mark. They are never `exact`; a mark
  over more than 6 lines, or in the margin with no text beside it, is `page`. Strokes
  on one page by one author closer than 12 pt merge into one item. Without a note the
  body is `(handwritten mark)`. No handwriting recognition and no model.
- `import` prints one line per skipped annotation subtype (links, form fields and
  other non-feedback annotations) with its count and pages, and `import --json` has a
  `skipped` array (`subtype`, `page`, `count`). Nothing is dropped silently.
- `doctor --pdf <file>` lists the annotation subtypes in a review PDF and which ones
  become items.
- Handoffs to overfull: `apply` and `sync` end with `Next: run "overfull check" before
  you send the new draft.` when they changed an item and the project has
  `overfull.yml` (hidden with `--json`, `--quiet` or `hints = false`).
  `letter --diff-pdf <file>` names a PDF with the changes highlighted, for example
  from `overfull diff`; the file must exist inside the project (exit code 3
  otherwise). The agent kit uses `overfull cite`, `overfull check --json` and
  `overfull diff` when overfull is installed.
- Interop v1 with overfull (`docs/interop.md`): one location object, shared exit
  codes, SARIF conventions, and `tool`, `version`, `schema_version` on every `--json`
  object. SARIF locations carry `uriBaseId: %SRCROOT%`.

### Accuracy

- Text-only mode finds the exact range for 98.7% of the corpus (was 43.3%), still
  with 0% wrong anchors. A short unique match counts as long when the text around it
  in the PDF agrees with the source; carets are placed by the longest unique text
  next to them. The corpus test prints why each remaining item is not exact, and a
  new gate keeps the text-only exact rate at 95.7% or more. The corpus marks phrases
  that occur once, so real reviews with repeated phrases will score lower.
- Without a SyncTeX file, the browser app shows a notice with the text-only rates and
  how to get the file (also from Overleaf); `proofback doctor` prints the same advice.
- Ink set: 3 forms of handwritten marks, wrong-anchor rate 0% with and without SyncTeX.
- Real-world set: `fixtures/real/` takes donated PDFs annotated in real applications,
  with a manifest and a ground-truth file each. The test reports metrics per
  application and gates the wrong-anchor rate under 1%. It is empty for now;
  `fixtures/real/README.md` explains how to donate, and `cargo xtask real-check <dir>`
  checks a donation (including that no author names are left).

### Security

- Annotation subtypes read from a PDF are escaped before they are printed, so a
  crafted PDF cannot put newlines or instructions into output that agents read.
- The `overfull diff` tip of `letter` prints a round's commit only when it is a plain
  hash or ref name.
- New fuzz targets: the PDF annotation reader (including `/InkList`) and the locator's
  query parser.

### Website and app

- Shared design base with overfull: `tokens.shared.css` (status colours, focus ring,
  monospace and document fonts), the same wordmark construction, and a footer line
  that links the two tools. Status text uses the shared `--ok`, `--warn`, `--error`
  and `--info` colours; red is kept for strike-outs and deletions.
- Commit Mono replaces JetBrains Mono. New favicon and social preview image.

### Documentation

- README: badges (CI, website, fuzzing, release, licence, Rust version), quick links,
  a feature summary, a table of contents, and the long reference tables folded away.
- README: tables of supported inputs and of what happens to each PDF annotation
  subtype; how to get the SyncTeX file without a local build and on Overleaf.
- Plan: the actual corpus, a scope rule (no new product surface before v1.0) and
  measurable v1.0 exit criteria.

## 0.2.0 (2026-11-25)

### Fixes

- Releases follow the repository's default branch, so the rename from `master` to
  `main` (or any later one) cannot stop them.
- PDF reading uses lopdf 0.47, which bounds stream decompression by default and fixes
  several crashes on malformed files.
- SyncTeX: a file with a huge `X Offset` or `Y Offset` overflowed when offsets were
  added to coordinates (a panic in debug builds, wrong positions in release builds).
  Found by fuzzing.
- LaTeX sources: a macro that uses itself several times expanded exponentially, so a
  500-byte file could take close to a minute to read. Macro expansion now has a fixed
  budget per file; beyond it, a macro counts as unknown text. Found by fuzzing.

### Website and app

- One type scale (7 sizes, 3 weights) and one set of colour tokens for the website and
  the browser app, replacing 19 font sizes and about 50 hard-coded colours.
- Landing page: plain section headings, an install section, and no filler (captions,
  revision table, colophon).
- Browser app: consistent buttons, aligned header, and the setup form keeps its width.
- Browser app: each deploy now gets its own offline cache. Before, a returning visitor
  could keep an old version of the app indefinitely.
- New social preview image matching the current site.

### Releases

- Every release now carries the Node package (`proofback-node.tgz`) and the VS Code
  extension (`proofback-vscode.vsix`), both tested before packing, with stable
  "latest" download links. Nothing is published to npm or the VS Code Marketplace.
- Optional Homebrew tap update when `HOMEBREW_TAP_TOKEN` is set.
- Linux release binaries link against glibc 2.17, so they run on every maintained
  distribution. A build on the newest runner image required glibc 2.43 and failed to
  start on Ubuntu 24.04 and older. The release now checks this, and runs each packaged
  binary before uploading it.
- Releases are automatic. From the GitHub website, run the Release workflow with
  patch, minor, major or an exact version: it bumps every version field, dates the
  changelog, commits to the default branch (`main`), builds, tags and publishes. Merging a version bump
  releases it too. Nothing is tagged or built by hand.
- `cargo xtask bump <patch|minor|major|X.Y.Z>` and `cargo xtask release-check` back
  this up locally; the release notes come from the changelog.

### CI

- The Pages deploy runs in its own job after the site artifact is uploaded. Doing both
  in one job could race and fail the deploy.
- Runs on the main branch are no longer cancelled by a newer push; only superseded
  pull-request runs are.
- Fuzzing on pull requests is deterministic (fixed seed and run count, 10-second limit
  per input), so it fails only for a bug the change can reproduce. Random fuzzing runs
  nightly in its own workflow, with a pinned nightly and `cargo-fuzz`.
- Dependabot groups updates into one pull request per ecosystem and now also covers
  Cargo and the VS Code extension.

## 0.1.0 (2026-11-25)

First release.

- Import reviewer feedback from annotated PDFs, notes in an email, and Word documents
  (tracked changes and comments), and map each item to the exact file, line and
  characters of the LaTeX or Typst source.
- Track decisions and replies in `.proofback/`, carry items across drafts with `sync`,
  apply suggested edits, and send answers back as an annotated PDF or a response letter.
- MCP server with guard rails, agent instructions, GitHub Action and SARIF output.
- Browser app (WebAssembly, runs offline), npm package and VS Code extension.
- Accuracy gates in CI: 97.8% exact and 0.4% wrong with SyncTeX on the synthetic corpus.
