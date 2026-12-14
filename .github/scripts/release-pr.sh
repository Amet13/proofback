#!/usr/bin/env bash
# Opens the release pull request: bumps the version, dates the changelog, pushes
# `claude/release-vX.Y.Z` and opens a pull request labelled `automerge`.
#
#   .github/scripts/release-pr.sh <patch|minor|major|X.Y.Z>
#
# Run it with a real token (an agent's or a person's gh login), never from a workflow: a
# branch pushed with the built-in GITHUB_TOKEN starts no pull_request run, and a run started
# by a dispatch does not satisfy the ruleset's required check, so that pull request could
# never merge. automerge.sh merges this one when CI passes and then starts release.yml.
# Needs a clean, up-to-date checkout of the default branch.
set -euo pipefail
bump="${1:?usage: release-pr.sh <patch|minor|major|X.Y.Z>}"
cd "$(git rev-parse --show-toplevel)"
base="$(gh repo view --json defaultBranchRef --jq .defaultBranchRef.name)"
[ -z "$(git status --porcelain)" ] || { echo "Working tree is not clean." >&2; exit 1; }
git fetch -q origin "$base"
git checkout -q -B release-tmp "origin/$base"
cargo xtask bump "$bump"
v="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
branch="claude/release-v$v"
git checkout -q -B "$branch"
git commit -qam "Release $v"
git push -q origin "HEAD:refs/heads/$branch"
gh label create automerge --color 0e8a16 --description "Merged automatically when CI passes" 2>/dev/null || true
gh pr create --base "$base" --head "$branch" --title "Release $v" --label automerge \
  --body "Version bump for v$v. It merges when the checks pass, and the merge starts the release."
gh issue list --state open --search '"Release due" in:title' --json number --jq '.[].number' |
  while read -r n; do gh issue close "$n" --comment "Release pull request opened for v$v." || true; done
