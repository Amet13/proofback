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
if ! files="$(gh api "repos/$GH_REPO/pulls/$pr/files" --paginate --jq '.[].filename')" || [ -z "$files" ]; then
  echo "Not labelled: the changed files of #$pr could not be read."
  exit 0
fi
if grep -qE '^(\.github/|scripts/lockfile-prereleases\.mjs$)' <<< "$files"; then
  echo "Not labelled: #$pr changes .github/ (workflows, scripts) or the pre-release guard; a person merges it."
  exit 0
fi
# Settings that decide what the supply chain accepts are not for an unattended merge either:
# the package manager's trust settings, dependency-policy files, install scripts, release and
# packaging files, and the Docker build. Every other file is fine.
sensitive='^(\.npmrc|\.yarnrc\.yml|deny\.toml|\.cargo/config\.toml|rust-toolchain\.toml|docker/Dockerfile|action\.yml|(packaging/)?install\.(sh|ps1)|flake\.nix|server\.json|SECURITY\.md)$|^(Formula|bucket)/|^\.husky/'
if grep -qE "$sensitive" <<< "$files"; then
  echo "Not labelled: #$pr changes package-manager, dependency-policy, install or packaging settings; a person merges it."
  exit 0
fi
# pnpm-workspace.yaml also carries harmless overrides that security fixes change. Everything
# outside its top-level `overrides:` block (release age, build scripts, trust policy, package
# lists) is a trust setting: the file is compared without that block, base against head, and a
# difference, or any failure to read either version, leaves the pull request for a person.
if grep -qx 'pnpm-workspace.yaml' <<< "$files"; then
  strip() { awk '/^overrides:/ { skip = 1; next } skip && /^[^ #]/ { skip = 0 } !skip' ; }
  base_ref="$(gh api "repos/$GH_REPO/pulls/$pr" --jq .base.sha)" || base_ref=""
  head_cfg="$(gh api "repos/$GH_REPO/contents/pnpm-workspace.yaml?ref=$sha" -H 'Accept: application/vnd.github.raw+json' | strip)" || head_cfg="?head"
  base_cfg="$(gh api "repos/$GH_REPO/contents/pnpm-workspace.yaml?ref=$base_ref" -H 'Accept: application/vnd.github.raw+json' | strip)" || base_cfg="?base"
  if [ -z "$base_ref" ] || [ "$head_cfg" != "$base_cfg" ]; then
    echo "Not labelled: #$pr changes pnpm-workspace.yaml outside its overrides (or it could not be compared); a person merges it."
    exit 0
  fi
fi
gh label create automerge --repo "$GH_REPO" --color 0e8a16 \
  --description "Merged automatically when CI passes" 2>/dev/null || true
gh pr edit "$pr" --repo "$GH_REPO" --add-label automerge
echo "Labelled #$pr automerge."
