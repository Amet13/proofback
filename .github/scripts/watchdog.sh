#!/usr/bin/env bash
# Opens one issue per workflow when a run on main, a scheduled run or a release tag run
# fails, and closes it when the next such run of the same workflow succeeds. GitHub mails
# nobody about a failed scheduled run, and a failed release would otherwise wait unseen.
#
#   .github/scripts/watchdog.sh <workflow name> <conclusion> <branch> <event> <run url>
#
# Pull request runs are ignored: their authors see them. Needs GH_TOKEN (issues: write)
# and GH_REPO.
set -euo pipefail
name="$1"
conclusion="$2"
branch="$3"
event="$4"
url="$5"
here="$(cd "$(dirname "$0")" && pwd)"

case "$event" in
  schedule | workflow_dispatch) ;;
  push) [ "$branch" = main ] || [[ "$branch" == v* ]] || { echo "Ignoring push run on $branch."; exit 0; } ;;
  *) echo "Ignoring $event run."; exit 0 ;;
esac

title="Automation failed: $name"
body="$(mktemp)"
case "$conclusion" in
  failure | timed_out)
    {
      echo "The latest run of the **$name** workflow on \`$branch\` ($event) failed: $url"
      echo
      echo "Fix the cause in a pull request. This issue closes itself when the next run of the"
      echo "workflow succeeds."
    } > "$body"
    ;;
  success) : > "$body" ;;
  *) echo "Nothing to report for conclusion $conclusion."; exit 0 ;;
esac
bash "$here/issue.sh" "$title" "$body"
