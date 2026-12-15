# Repository standards

One set of rules for every repository in the paper pipeline: overfull, proofback, paperlock
and the paper-pipeline hub. This page is the baseline; a repository may add to it, never loosen it.

## Repository settings

- Squash merge only; PR title and body become the commit; branches deleted on merge; auto-merge allowed.
- Issues on. Wiki, projects and discussions off.
- Description, homepage (the tool's Pages site) and topics set; the shared topic is `paper-pipeline`.
- Secret scanning, push protection, Dependabot alerts and security updates, private vulnerability reporting: on.
- Immutable releases on. Default workflow token read-only. Actions pinned by commit SHA.
- CodeQL default setup is off. Each repository runs its own `codeql.yml` (workflows plus the main language)
  on source changes and weekly, so main pushes do not burn free minutes.

## Rulesets

- `main`: pull request required, status check **CI passed** required (proofback also lists its job checks),
  linear history, no force push, no deletion, no bypass.
- `release tags`: `v*.*.*` cannot be updated or deleted, creation allowed, no bypass (tools only: the hub, paper-pipeline, has no releases, tags or tag ruleset).
- Environments `release` and `github-pages` are limited to `main` and `v*` tags.

## Labels

`automerge`, `bug`, `enhancement`, `dependencies`, `github_actions`, `rust`, `security`,
`documentation`, `release-blocker`, `maintenance`, `help wanted`, `question`, `duplicate`,
`invalid`, `wontfix`, plus the roadmap labels `pipeline` and `m1` to `m4`. Same names and colours everywhere.

## Files every repository has

`README.md`, `LICENSE`, `CHANGELOG.md` (with `## Unreleased`), `SECURITY.md`, `CONTRIBUTING.md`,
`CODE_OF_CONDUCT.md`, `AGENTS.md`, `RELEASING.md` (tools only), `.github/CODEOWNERS`, `.github/dependabot.yml`
(one weekly pull request for all ecosystems, 7-day cooldown), `.github/PULL_REQUEST_TEMPLATE.md`,
issue templates (bug report, feature request, `config.yml` with the private security link),
`deny.toml` for Rust.

## CI conventions

- Pull request checks run on Linux only. Windows runs on `main`; macOS runs weekly and on release.
- Branches of agents and Dependabot are pushed, so `ci.yml` runs on `push` (`main`, `claude/**`,
  `dependabot/**`), never on `pull_request` and never `pull_request_target`.
- One required check named **CI passed** that depends on every job and never changes name.
- `permissions: contents: read` by default, `persist-credentials: false`, every action pinned by SHA.
- Nobody re-runs or dispatches CI to push a merge through; a red PR is fixed by pushing a fix.

## Automation

- Agents act only on issues and pull requests by Amet13, Dependabot and their own `claude/*` branches.
- Pull requests are never drafts. They carry the `automerge` label; `automerge.yml` merges them
  once CI is green.
- `.github/scripts/protected-files.sh` makes automerge refuse a pull request that touches
  `.github/`, install scripts, `deny.toml`, toolchain or cargo config, or package-manager trust
  settings. Those wait for a person. Never loosen that guard.
- The watchdog opens "Automation failed: <workflow>" issues for failed runs on `main`, scheduled
  runs and release runs, and closes them on the next success.

## Releases

The three tools release automatically, with no approval: see each tool's `RELEASING.md`. The hub has no release cycle. Patch and minor releases start
from `release-proposal.yml` on Mondays; hotfix and major releases start from the release-readiness
agent. Every release has checksums and signed provenance; tags are protected and immutable.
