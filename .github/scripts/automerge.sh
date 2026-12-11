#!/usr/bin/env bash
# Merges the open same-repository pull request for <branch> labelled `automerge` when its
# head is <sha>, every check run on <sha> passed and the branch is not behind main, then
# starts the Rust workflow on main (a merge made with GITHUB_TOKEN starts no workflows by
# itself). Release is not started: it runs on a version change, which these pull
# requests never make.
#
# A branch behind main was tested without main's newest commits, so it is not merged: main
# is merged into it and the Rust workflow is dispatched on it (a branch updated with
# GITHUB_TOKEN gets only pull_request runs that wait for a person's approval; the
# dispatched run does not). That run's `automerge` job calls this script again and merges.
# When the update fails, an issue asks a person to press "Update branch"; it closes when
# the pull request merges.
#
# Only pull requests opened by the repository owner, the repository's own workflows or
# Dependabot are merged; anyone else's is left for a person, even with the label.
#
#   .github/scripts/automerge.sh <branch> <sha> [check suite to ignore]
#
# Needs GH_TOKEN (contents: write, pull-requests: write, actions: write, checks: read,
# issues: write) and GH_REPO. Never checks out or runs the pull request's code.
set -euo pipefail
branch="$1"
sha="$2"
ignore_suite="${3:-0}"
here="$(cd "$(dirname "$0")" && pwd)"
owner="${GH_REPO%%/*}"

pr="$(SHA="$sha" OWNER="$owner" gh pr list --head "$branch" --state open \
  --json number,headRefOid,labels,isCrossRepository,author \
  --jq '[.[] | select(.isCrossRepository == false and .headRefOid == env.SHA
      and any(.labels[]; .name == "automerge")
      and (.author.login | IN(env.OWNER, "app/github-actions", "github-actions[bot]",
        "app/dependabot", "dependabot[bot]")))][0].number // empty')"
if [ -z "$pr" ]; then
  echo "No open same-repository PR labelled automerge at $sha opened by $owner, GitHub Actions or Dependabot."
  exit 0
fi

# The checks that decide a merge run the branch's own workflow files, and the label can be
# put on by anyone who can write to the repository (a workflow on any branch can open a pull
# request as the GitHub Actions bot and label it). So whoever opened it, a pull request that
# changes .github/ (workflows, these scripts), the pre-release guard or supply-chain
# settings is never merged here: a person merges it. Only Dependabot's pull requests, which
# GitHub itself authors, may bump action pins. Fails closed when the files cannot be read.
author="$(gh pr list --head "$branch" --state open --json number,author \
  --jq ".[] | select(.number == $pr) | .author.login")" || author=""
# A rename lists both paths (the old one may be protected); the API stops at 3000 files.
pr_files="$(gh api "repos/$GH_REPO/pulls/$pr/files" --paginate --jq '.[] | .filename, (.previous_filename // empty)')" || pr_files=""
if [ -z "$pr_files" ] || [ "$(wc -l <<< "$pr_files")" -ge 2900 ]; then
  echo "Not merging #$pr: its changed files could not be read."
  exit 0
fi
# shellcheck source=protected-files.sh
. "$here/protected-files.sh"
dependabot=false
case "$author" in app/dependabot | dependabot\[bot\]) only_dependabot_commits "$pr" && dependabot=true ;; esac
case "$dependabot" in
  true) ;;
  *)
    if grep -qE "$PROTECTED_ALL" <<< "$pr_files" ||
      { [ "$author" = "$owner" ] && grep -qE "$PROTECTED_AGENT" <<< "$pr_files"; } ||
      pnpm_trust_changed "$pr" "$sha" "$pr_files"; then
      echo "Not merging #$pr: it changes .github/ or supply-chain settings; a person merges it."
      exit 0
    fi
    ;;
esac

# A push made with GITHUB_TOKEN (an agent's, update-branch) starts no workflow, so a head
# commit can have no rust.yml run at all and would wait forever. Dispatch one (a dispatch
# made with GITHUB_TOKEN is allowed); the run's own automerge step merges when it passes.
runs="$(gh run list --workflow rust.yml --commit "$sha" --limit 1 --json databaseId --jq length)"
if [ "$runs" = "0" ]; then
  gh workflow run rust.yml --ref "$branch"
  echo "#$pr has no rust.yml run at $sha (pushed with a token that starts no workflows): started one."
  exit 0
fi

# "failed <name>" or "pending <name>" for every check run that has not passed.
checks="$(gh api "repos/$GH_REPO/commits/$sha/check-runs?per_page=100" --paginate \
  --jq ".check_runs[] | \"seen\", (select(.check_suite.id != $ignore_suite) |
    if .status != \"completed\" then \"pending \" + .name
    elif (.conclusion as \$c | [\"success\",\"skipped\",\"neutral\"] | index(\$c)) then empty
    else \"failed \" + .name end)")"
if ! grep -q '^seen$' <<< "$checks"; then
  echo "Not merging #$pr yet: no check has started on $sha."
  exit 0
fi
checks="$(grep -v '^seen$' <<< "$checks" || true)"
if grep -q '^failed ' <<< "$checks"; then
  echo "Not merging #$pr; failed:"
  sed -n 's/^failed //p' <<< "$checks"
  exit 0
fi
if [ -n "$checks" ]; then
  echo "Not merging #$pr yet; waiting for:"
  sed -n 's/^pending //p' <<< "$checks"
  exit 0
fi

behind_title="Automation pull request #$pr is behind main"
behind="$(gh api "repos/$GH_REPO/compare/main...$sha" --jq .behind_by)"
if [ "$behind" -gt 0 ]; then
  if gh api -X PUT "repos/$GH_REPO/pulls/$pr/update-branch" -f expected_head_sha="$sha" > /dev/null; then
    gh workflow run rust.yml --ref "$branch"
    echo "#$pr is $behind commit(s) behind main: merged main into $branch and started rust on it; that run merges it."
    exit 0
  fi
  body="$(mktemp)"
  {
    echo "Pull request #$pr passed CI but is $behind commit(s) behind main. Press \"Update"
    echo "branch\" on the pull request (CI then runs again and the pull request merges"
    echo "itself), or close it."
    echo
    echo "This issue closes itself when the pull request is merged."
  } > "$body"
  bash "$here/issue.sh" "$behind_title" "$body"
  exit 0
fi

gh pr merge "$pr" --squash --delete-branch
empty="$(mktemp)"
: > "$empty"
bash "$here/issue.sh" "$behind_title" "$empty" > /dev/null || true
gh workflow run rust.yml --ref main
# A release pull request (opened by release.yml): the merge starts no workflow, so start the
# run that releases the merged version (no bump: it releases the unreleased version).
case "$branch" in claude/release-v*) gh workflow run release.yml --ref main ;; esac
echo "Merged #$pr and started rust on main."
