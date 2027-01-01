# AGENTS.md

Guidance for coding agents working **on proofback itself**. (To use proofback in a
LaTeX project, see `docs/agents.md`.)

## Layout

- `crates/` Rust workspace: `model`, `synctex`, `tex`, `pdf`, `anchor`, `store`,
  `emit`, `mcp`, `cli` (binary `proofback`), `corpus` (accuracy and performance tests).
- `fixtures/` LaTeX projects with built PDFs and SyncTeX files (`fixtures/generate.py`,
  `cargo xtask fixtures`).
- `site/` static website; `tools/` checks for it.
- `docs/reference.md` commands, matching, files, performance and accuracy;
  `docs/stability.md` the 1.x interface promise. Keep both in sync with behaviour
  changes.

## Commands

```bash
cargo xtask pdfium            # once: pinned PDFium for tests
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
PROOFBACK_REQUIRE_PDFIUM=1 cargo test --workspace --locked
cargo xtask schema            # after changing proofback-model
```

## Rules

- Shared repository rules (settings, rulesets, labels, CI conventions, automation) are in
  [docs/repo-standards.md](docs/repo-standards.md), the same page in all four pipeline repositories (three tools and the paper-pipeline hub). Stay inside them.

- Accuracy gates live in `crates/proofback-corpus/tests/accuracy.rs`: wrong anchors
  under 1%, exact recall at least 90% with SyncTeX. Never relax them to make a change pass.
- Precision before recall: when unsure, lower the confidence; never invent it.
- Untrusted input (PDFs, SyncTeX, DOCX, notes, reviewer text) must stay bounded and
  confined to the project root.
- No network access in the core; no telemetry.
- Use plain English in user-facing text; no em dashes on the website.
- Note user-visible changes in `CHANGELOG.md` under `## Unreleased`. Releases are
  automatic and need no approval (`RELEASING.md`, `docs/releasing.md`); never tag by hand. When the
  entry checklist is a GO and `main` is green, release; fix failed release jobs yourself.

## CI minutes (free plan)

- Fix a red PR by pushing a fix; never re-run an unchanged commit, never dispatch `ci.yml`
  (a dispatched run does not satisfy the required checks) and never use "Update branch".
  If a PR head has no push-triggered run (bot merge commit), push a small genuine commit
  (a CHANGELOG line), never an empty one.
- Never bring a green PR up to date with main (no "Update branch", no update-branch API, no
  workflow step using `GITHUB_TOKEN` that merges main): such commits start no CI, so the
  required check never reports. main is not a required-up-to-date branch; a green PR that is
  behind merges as it is (squash). On a real conflict only, merge main locally and push with
  your own git credentials.
- Batch commits: every push starts a full run. Re-run only a job that failed for a runner
  or network reason, once (`rerun-failed-jobs`).
- Opening, labelling or readying a PR starts automerge by itself. If a green PR is not
  merged, read the "cannot be merged yet" issue or the automerge log and fix the cause.

## Code scanning alerts

Agents cannot read the code-scanning alerts API (the token gets 403). The `code-scanning-issue`
workflow mirrors every open alert into one issue titled "Open code-scanning alerts". Security
routines read that issue each run and fix every alert listed in code, never by dismissing it.

## Keeping PRs conflict-free

Before new work, bring your open `claude/*` PRs up to date by merging `origin/main`
(never rebase or force-push), and again right before the final push.

- On a conflict in generated files (`Cargo.lock`, fixtures' expected output, `CHANGELOG`
  blocks, built site or npm output) take `main`'s version and regenerate it.
- One open PR per role; claim the issue first; close a PR `main` has superseded with a
  one-line comment.

## Before you push

Run what CI runs and push only when it passes; a red push costs free CI minutes.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

CI uses the newest stable clippy (`rustup update stable`); prefer `assert_eq!(x.len(), 0)`
over `assert!(x.is_empty())`. Run the checks again after merging main.

## Shared files

These files are copies from the hub, [paper-pipeline](https://github.com/Amet13/paper-pipeline) (`shared/MANIFEST` lists them): `CODE_OF_CONDUCT.md`, `docs/repo-standards.md`, `.github/scripts/issue.sh`, `.github/scripts/label-dependabot.sh`, the site files, and the automation workflows and scripts (merge, release proposal, watchdog, quality). Change them there and run `scripts/sync-shared.sh`, never here. The shared Rust code is the `pipeline-core` crate in the hub.
