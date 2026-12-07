# Releasing

Releases are automatic; nobody clones, tags or builds by hand.
`.github/workflows/release.yml` does everything.

## How to release

From the GitHub website:

1. Make sure `CHANGELOG.md` on `main` describes the changes under `## Unreleased`
   (contributors add a line there with each pull request).
2. Open **Actions, Release, Run workflow** on `main` and set **bump** to `patch`,
   `minor`, `major` or an exact version such as `1.0.0`.

The workflow then sets the version in every manifest and `Cargo.lock`, turns
`## Unreleased` into `## 1.0.0 (date)` (leaving a fresh `## Unreleased` above it) and
commits that to `main` as "Release 1.0.0". It then starts a second Release run on
`main`, which builds that commit, tags `v1.0.0` and publishes the GitHub Release with
the changelog section as its notes. Each run builds only the commit it started on.

Merging a pull request that changes the version (for example one made with
`cargo xtask bump minor`) releases it the same way: on every push to `main` the
workflow checks whether the version in `Cargo.toml` has been released, and releases
it if not. Pushes that leave the version alone build nothing.

An exact version with a suffix, such as `1.0.0-rc.1`, becomes a GitHub pre-release,
and the Homebrew tap is left alone.

If the version fields or the changelog disagree, the run fails before anything is
built or published.

## What the workflow does

| Job | Result |
|---|---|
| prepare | Optional version bump commit; decides whether to release; fails unless every version field, `Cargo.lock` and `CHANGELOG.md` agree |
| build | Archives for Linux, macOS and Windows (x86_64 and ARM64) with PDFium, SHA-256 files and signed build provenance. Linux links against glibc 2.17; each binary is run before upload |
| vsix | VS Code extension, tested and packed as `proofback-vscode.vsix` |
| node | Node package, checked against the native result and packed as `proofback-node.tgz` |
| publish | Checks the release-file contract (below), then tags `vX.Y.Z` and publishes the GitHub Release with the changelog section as notes and all of the above, plus `install.sh`, `install.ps1` and `proofback.rb` |
| homebrew | Optional: commits `Formula/proofback.rb` to a tap repository |

Everything ships through the GitHub Release; no npm or Marketplace account is used.
The installers and the files above have stable "latest" links:

```bash
npm install https://github.com/Amet13/proofback/releases/latest/download/proofback-node.tgz
code --install-extension proofback-vscode.vsix   # after downloading it from the release
```

## Release files other projects depend on

These are a contract. A release that breaks it fails before anything is published:
the publish job runs `packaging/check-release-files.py` on the files it is about to
upload.

| File | Who depends on it | Contract |
|---|---|---|
| `proofback-node.tgz` | [overfull](https://github.com/Amet13/overfull) pins `https://github.com/Amet13/proofback/releases/download/vX.Y.Z/proofback-node.tgz` as an optional dependency (overfull 3.3.0 pins `v0.3.0`) | Published with every release under exactly this name. Its Node API, `load()` and `locate(pdf, { synctex, sources, queries })` with the query and result shapes of `site/schema/locate-v1.json`, changes only with a major version. |
| `proofback-vscode.vsix` | Users, through the stable "latest" link | Published with every release under exactly this name. |

The check fails when either file is missing, when the Node package's name or version
is wrong, when its engine files are missing, or when `lib/index.js` stops exporting
`load` and `locate` or `lib/index.d.ts` loses their declarations. Run it on a folder
of release files with:

```bash
python3 packaging/check-release-files.py <folder> <version>
```

## Continuous integration

`.github/workflows/rust.yml` runs only the jobs a commit needs. Its first job,
`changes`, runs `.github/scripts/ci-changes.sh` on the commit's changed files:

| Job | Runs when these change |
|---|---|
| lint, test (Linux and Windows; macOS too on `main`, weekly and manual runs), msrv, wasm | Rust code, fixtures, `xtask`, Cargo files, `site/schema`, the Action script, `.github/tests`, Dependabot config |
| deny | Cargo manifests, `Cargo.lock`, `deny.toml` |
| fuzz (deterministic) | `fuzz/`, the parser crates (`synctex`, `tex`, `pdf`, `model`), `Cargo.lock` |
| perf | Rust code, `xtask`, the fixture generator, Cargo files |
| fixtures (TeX Live rebuild) | `fixtures/`, `xtask/` |
| vscode | `integrations/vscode/` |

macOS tests stay off pull requests because GitHub's macOS runners are often
unavailable (a job waits 15 minutes, then is cancelled); after a merge they run on
`main`. A change to documentation alone runs none of the jobs. A change to the workflow or the
script, a manual run, and the weekly run on Monday run everything; the weekly run
catches TeX Live drift in the fixtures and new advisories in `cargo deny`. Nightly
random fuzzing stays in `fuzz.yml`. Rust build caches are saved only from `main`,
so pull requests start from a warm cache, and a newer commit cancels the older run
on the same branch. `.github/tests/test_ci_changes.py` checks the selection.

## Dependency updates

Dependabot opens one pull request a week, on Monday, for every ecosystem together:
GitHub Actions, Cargo, and npm in `tools/` and `integrations/vscode/`
(`.github/dependabot.yml`, one multi-ecosystem group named `weekly`). CI runs once on
the batch and it merges once. Nothing merges it automatically; review and merge it
like any other pull request.

- New versions wait 7 days before Dependabot proposes them (`cooldown`), since a
  hijacked release is usually found and pulled within days. Security updates are
  not delayed.
- Cargo gets minor and patch updates only; raise a Cargo major by hand.
- `@types/vscode` is never updated automatically: it sets the extension's minimum
  VS Code version, which is raised on purpose.

`.github/tests/test_dependabot.py` (run by the lint job) keeps every entry in the
`weekly` group and keeps these rules.

## Optional: Homebrew tap

A tap is an ordinary repository on the same GitHub account, so no new account is
needed. To turn it on, create the repository (default `Amet13/homebrew-tap`; set the
`HOMEBREW_TAP_REPO` variable to use another) and add a fine-grained token with Contents
read and write on that repository only as the `HOMEBREW_TAP_TOKEN` secret. Users then
install with `brew install amet13/tap/proofback`. Without the secret the job prints a
notice and the formula is still attached to the release.

## Checking a release without publishing

Run the Release workflow with **bump** left empty, on any branch other than `main`,
or on `main` when the current version is already released. It builds every file and
runs the checks but publishes nothing.

## Requirements

Releases come from the repository's default branch (`main`); the workflow reads
its name at run time, so renaming the branch does not break releases. The workflow
pushes the "Release" commit there with the built-in token. If a branch protection
rule blocks that, allow GitHub Actions to bypass it, or release by merging a version
bump instead.

## Keeping the repository up to date

Workflows keep routine work off a person's list:

- **Automerge** first labels Dependabot's weekly pull request `automerge` when its
  description lists no major update (major updates, and descriptions it cannot read, wait
  for a person), then merges a labelled pull request (opened by the owner, a workflow or
  Dependabot) once every check on its head commit has passed, then starts Rust on `main`.
  A pull request behind `main` is not merged: an issue asks for "Update branch".
- **Watchdog** opens "Automation failed: <workflow>" when Rust, Release, Fuzz or Website
  fails on `main`, on a schedule or on a tag, and closes it when the next run succeeds.
- **Interop** compares `docs/interop.md` with overfull's copy on every pull request that
  touches it and weekly; the watchdog reports a difference. Merge the change in both
  repositories.
- **Release proposal** opens "Release X.Y.Z" on the 1st of each month when
  `## Unreleased` has entries and shipped files changed: a minor bump when it has an
  `### Added` section, else a patch bump, never a major one. Merging it publishes the
  release; close it to skip a month. It needs the setting "Allow GitHub Actions to create
  and approve pull requests" (Settings, Actions, General).
