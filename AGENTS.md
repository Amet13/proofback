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
cargo fmt --all
cargo clippy --workspace --all-targets
PROOFBACK_REQUIRE_PDFIUM=1 cargo test --workspace
cargo xtask schema            # after changing proofback-model
```

## Rules

- Shared repository rules (settings, rulesets, labels, CI conventions, automation) are in
  [docs/repo-standards.md](docs/repo-standards.md), the same page in all four pipeline repositories. Stay inside them.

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

## CI minutes (free plan: keep them low)

- Opening, labelling or readying a PR starts automerge by itself (pull_request event), and
  every finished CI run does too; nothing needs a re-run to "kick" it.
- A red PR is fixed by pushing a fix (the push runs CI once). Never re-run an unchanged
  commit. If a PR head has no push/`pull_request` CI run
  (for example the head is a `web-flow`/bot merge commit from "Update branch" or automerge),
  never dispatch `rust.yml` (a dispatched run does not satisfy the required checks) and never use
  "Update branch". Push a real commit with your own credentials instead: rebase the `claude/*`
  branch onto main and `git push --force-with-lease`, or add a small genuine commit (a CHANGELOG
  line); never an empty commit.
- If a PR passed CI but is not merged, read the "cannot be merged yet" issue or the
  automerge run log and fix the cause (conflict: merge main into the branch).
- Re-run only a job that failed for a runner or network reason, once, and only that job
  (`rerun-failed-jobs`).
- Don't push several commits in a row; batch them, each push starts a full run.

## Code scanning alerts

Agents cannot read the code-scanning alerts API (the token gets 403). The `code-scanning-issue`
workflow mirrors every open alert into one issue titled "Open code-scanning alerts". Security
routines read that issue each run and fix every alert listed in code, never by dismissing it.

## Keeping PRs conflict-free

Many scheduled agents work in parallel, so PRs collide on a few shared files. Before
starting new work, list your open `claude/*` PRs (`gh api repos/Amet13/proofback/pulls`)
and bring each one up to date with `main` (merge `origin/main`, never rebase or force-push);
a PR that is still conflicted gets fixed first, new work waits.

- Never hand-merge generated files (`Cargo.lock`, fixtures' expected output, `CHANGELOG`
  blocks, built site or npm output). On a conflict, take `main`'s version
  (`git checkout --theirs <file>`) and regenerate it with its command, then commit.
- Run that merge right before the final push too, so the PR is current when CI starts.
- Keep one open PR per role, and claim the issue first; do not start a slice that another
  open `claude/*` PR already touches.
- Close a PR that `main` has superseded, with a one-line comment saying which PR replaced it.

## Before every push

Run the same lint, format and type checks CI runs, locally, and push only when they all pass. A push that goes red costs free CI minutes and holds up the merge queue. Never push a fix you did not run.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked
```

CI uses the newest stable clippy, which can be newer than yours (`rustup update stable`). Prefer `assert_eq!(x.len(), 0)` over `assert!(x.is_empty())`. After merging main into a branch, run the checks again before pushing the merge.
