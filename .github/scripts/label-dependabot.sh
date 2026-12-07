#!/usr/bin/env bash
# Labels Dependabot's weekly pull request `automerge` when it holds only patch, minor and
# digest updates. A pull request with a major update (or one this script cannot read)
# stays unlabelled for a person: when in doubt, nothing is merged.
#
#   .github/scripts/label-dependabot.sh <branch> <sha>
#
# Reads the "Updates `name` from A to B" lines of the pull request's description, so it
# needs no pull_request_target workflow. Needs GH_TOKEN (pull-requests: write) and GH_REPO.
set -euo pipefail
branch="$1"
sha="$2"

row="$(SHA="$sha" gh pr list --head "$branch" --state open \
  --json number,headRefOid,isCrossRepository,author,body \
  --jq '[.[] | select(.isCrossRepository == false and .headRefOid == env.SHA
      and (.author.login | IN("app/dependabot", "dependabot[bot]")))][0] // empty')"
if [ -z "$row" ]; then
  echo "Not a Dependabot pull request at $sha."
  exit 0
fi
pr="$(jq -r .number <<< "$row")"

updates="$(jq -r .body <<< "$row" | grep -E '^Updates `[^`]+` from ' || true)"
if [ -z "$updates" ]; then
  echo "Not labelled: no 'Updates ... from A to B' lines in the description."
  exit 0
fi
majors=""
while IFS= read -r line; do
  name="$(sed -E 's/^Updates `([^`]+)`.*/\1/' <<< "$line")"
  from="$(sed -E 's/^.* from ([^ ]+) to .*/\1/' <<< "$line")"
  to="$(sed -E 's/^.* to ([^ ]+).*/\1/' <<< "$line")"
  # Digests (hex hashes) and unparsable versions have no leading number.
  if [[ "$from" =~ ^v?([0-9]+)\. && "$to" =~ ^v?([0-9]+)\. ]]; then
    f="${from#v}"; t="${to#v}"
    if [ "${f%%.*}" != "${t%%.*}" ]; then majors="$majors $name"; fi
  fi
done <<< "$updates"
if [ -n "$majors" ]; then
  echo "Not labelled: major updates wait for a person:$majors"
  exit 0
fi
gh label create automerge --repo "$GH_REPO" --color 0e8a16 \
  --description "Merged automatically when CI passes" 2>/dev/null || true
gh pr edit "$pr" --repo "$GH_REPO" --add-label automerge
