# Releasing proofback

Releases are planned, gated and published by agents and workflows. No person
approves one. This page is the process: the cadence, each release's goal, the
checklists, the gates and who runs what. The mechanics of the Release workflow
(bump, build, publish) are in [docs/releasing.md](docs/releasing.md).

## Release types

| Type | Cadence | Goal of the release | Version rule |
| --- | --- | --- | --- |
| Patch | Mondays, when the last release is at least 7 days old and shipped files changed | Fixes, dependency updates and docs for shipped behaviour, no new feature | `## Unreleased` has no `### Added` section |
| Minor | Mondays, when the last release is at least 14 days old | The next slice of the roadmap: one sentence naming the new commands, flags or importers | `## Unreleased` has `### Added`; everything is additive (`docs/stability.md`) |
| Hotfix | Any day, at once | Repair a regression, a wrong anchor or a security problem in the latest release | Patch bump; skips the wait, not the gates |
| Major | When its milestone has no open issue; at most one a quarter | A breaking change that cannot wait: a removed flag, an exit code or a `schema_version` change, with the migration path | Breaking entries; released as `N.0.0` after `N.0.0-rc.1` has been out for 7 days |

`release-proposal.yml` starts patch and minor releases (`.github/scripts/release-level.sh`
picks the level from the changelog). The release-readiness agent starts a hotfix or a
major release with the Release workflow and the version it names.

## Each release has a goal and a tracking issue

The release-readiness routine opens "Release vX.Y.Z: <goal>" as soon as
`## Unreleased` has entries and keeps it current. The goal is one sentence from the
changelog. The issue holds the checklists below with their results, the proposed
version and the draft notes, and is closed when the release is published.

## Entry checklist (before the release starts)

- [ ] `main` is green: Rust (lint, test on Linux, Windows and macOS, msrv, wasm, deny, fixtures, vscode), Website, CodeQL, fuzz.
- [ ] `## Unreleased` covers every user-visible change since the last tag, in one `Added`, `Changed` and `Fixed` section each.
- [ ] `docs/reference.md`, `docs/stability.md` and `site/schema` match the behaviour; `docs/interop.md` matches overfull's copy.
- [ ] The level follows semver: additions only for patch and minor; `schema_version` unchanged.
- [ ] The accuracy gates in `crates/proofback-corpus/tests/accuracy.rs` pass unchanged (wrong anchors under 1%, exact recall at least 90%).
- [ ] No open issue labelled `release-blocker`; no open `claude/*` pull request marked as part of this release.
- [ ] No open `cargo deny` advisory.
- [ ] Hotfix: the cause is named in the issue and a test fails without the fix.
- [ ] Major only: deprecation announced in an earlier minor, migration guide in `docs/`, `N.0.0-rc.1` out for 7 days.

## Gates (all required, none skippable)

1. Pull request Rust checks passed (Linux).
2. The full Rust run on `main` passed on the release commit, macOS and Windows included.
3. CodeQL has no new alert on `main`.
4. Accuracy and performance tests in `proofback-corpus` pass.
5. The Release workflow's `prepare` job: every version field, `Cargo.lock` and `CHANGELOG.md` agree.
6. `packaging/check-release-files.py`: `proofback-node.tgz` and `proofback-vscode.vsix` meet the contract overfull depends on.
7. Every built binary runs (the build job executes each one before upload).

## Exit checklist (after publishing)

- [ ] The Release run finished green: tag, GitHub Release, archives, checksums, provenance, `install.sh`, `install.ps1`, `.vsix`, `.tgz`.
- [ ] Smoke test: `install.sh` from the release installs a binary whose `--version` is the new version.
- [ ] The release notes match the changelog section.
- [ ] If the interop contract or `proofback-node.tgz` changed, overfull's pin is updated in a pull request there.
- [ ] The tracking issue is closed with a link to the release.
- [ ] 24 hours later: no new "Automation failed" issue and no regression report. If there is one, cut a hotfix.

## Who runs what

- **Every Monday 04:11 UTC:** `release-proposal.yml` starts the Release workflow when the cadence and `main` allow it.
- **Release-readiness routine:** keeps the tracking issue, decides hotfix and major releases, and when the checklist is a GO and `main` is green, starts the release itself. If a release job fails, it fixes the cause and runs it again.
- **Watchdog:** opens "Automation failed: Release" and closes it on the next success.

## Rules for agents

- Follow semver from the changelog. Never relax an accuracy gate to ship.
- Fix a failed release job yourself. Re-run only the failed job, once, for a runner or network reason; a code failure needs a fix pull request.
- Never skip a gate or a checklist item. If a gate cannot pass, fix the cause or wait for the next Monday.
- Never delete or move a published tag. Fix forward with a patch.
- Keep the CI-cost rules: pull request checks on Linux only, no re-runs or dispatches to force a merge.

## Opening the release pull request

Run `bash .github/scripts/release-pr.sh <patch|minor|major|X.Y.Z>` from a clean checkout of the default branch with a real token (an agent's or a person's `gh` login). The weekly Release proposal only opens a `Release due` issue. The pull request must not be opened by a workflow: a push made with the built-in token starts no pull_request run, and a dispatched run does not satisfy the ruleset's required check, so such a pull request can never merge. automerge.sh merges this one when CI passes and then starts release.yml, which releases the merged version.
