#!/usr/bin/env bash
# Labels a pull request `automerge` when the repository owner's agents opened it: a
# same-repository `claude/*` branch, by the owner, not a draft, changing nothing under .github/
# (a change to what runs with write access stays for a person). Called by automerge.yml
# after ci and codeql passed, so the label never starts a merge that CI has not cleared;
# automerge.sh then re-checks every check run and merges.
#
#   .github/scripts/label-agent.sh <branch> <sha>
#
# Needs GH_TOKEN (pull-requests: write) and GH_REPO.
set -euo pipefail
branch="$1"
sha="$2"
owner="${GH_REPO%%/*}"

case "$branch" in claude/*) ;; *) echo "Not an agent branch."; exit 0 ;; esac
pr="$(SHA="$sha" OWNER="$owner" gh pr list --head "$branch" --state open \
  --json number,headRefOid,isCrossRepository,isDraft,author \
  --jq '[.[] | select(.isCrossRepository == false and .isDraft == false
      and .headRefOid == env.SHA and .author.login == env.OWNER)][0].number // empty')"
if [ -z "$pr" ]; then
  echo "No open non-draft pull request by $owner at $sha."
  exit 0
fi
# Fail closed: the list is read into a variable first (a pipe into grep -q would end the
# gh call with SIGPIPE on a long list), and an API error labels nothing.
if ! files="$(gh api "repos/$GH_REPO/pulls/$pr/files" --paginate --jq '.[] | .filename, (.previous_filename // empty)')" || [ -z "$files" ] || [ "$(wc -l <<< "$files")" -ge 2900 ]; then
  echo "Not labelled: the changed files of #$pr could not be read."
  exit 0
fi
if grep -qE '^(\.github/|scripts/lockfile-prereleases\.mjs$)' <<< "$files"; then
  echo "Not labelled: #$pr changes .github/ (workflows, scripts) or the pre-release guard; a person merges it."
  exit 0
fi
# Settings that decide what the supply chain accepts are not for an unattended merge either
# (protected-files.sh); automerge.sh re-checks them at merge time.
# shellcheck source=protected-files.sh
. "$(dirname "$0")/protected-files.sh"
if grep -qE "$PROTECTED_AGENT" <<< "$files" || grep -qE "$PROTECTED_ALL" <<< "$files" ||
  pnpm_trust_changed "$pr" "$sha" "$files"; then
  echo "Not labelled: #$pr changes package-manager, dependency-policy, install or packaging settings; a person merges it."
  exit 0
fi
gh label create automerge --repo "$GH_REPO" --color 0e8a16 \
  --description "Merged automatically when CI passes" 2>/dev/null || true
gh pr edit "$pr" --repo "$GH_REPO" --add-label automerge
echo "Labelled #$pr automerge."
