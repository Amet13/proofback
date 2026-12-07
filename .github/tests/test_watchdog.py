"""watchdog.sh opens, updates or closes one issue per failing workflow, and ignores
pull request runs. A fake `gh` on PATH records what it was asked to do."""
import os
import pathlib
import subprocess
import tempfile
import unittest

SCRIPTS = pathlib.Path(__file__).resolve().parents[1] / "scripts"

FAKE_GH = """#!/usr/bin/env bash
echo "$@" >> "$GH_LOG"
case "$1 $2" in
  "issue list") [ -n "${OPEN_ISSUE:-}" ] && echo "$OPEN_ISSUE" ;;
  "issue create") ;;
esac
exit 0
"""


def run(*args, open_issue=""):
    with tempfile.TemporaryDirectory() as tmp:
        fake = pathlib.Path(tmp) / "gh"
        fake.write_text(FAKE_GH)
        fake.chmod(0o755)
        log = pathlib.Path(tmp) / "log"
        env = dict(
            os.environ,
            PATH=f"{tmp}:{os.environ['PATH']}",
            GH_LOG=str(log),
            GH_REPO="o/r",
            OPEN_ISSUE=open_issue,
        )
        subprocess.run(["bash", str(SCRIPTS / "watchdog.sh"), *args], env=env, check=True,
                       capture_output=True)
        return log.read_text() if log.exists() else ""


class Watchdog(unittest.TestCase):
    def test_failure_on_main_opens_an_issue(self):
        log = run("Rust", "failure", "main", "push", "https://x/run/1")
        self.assertIn("issue create --title Automation failed: Rust", log)

    def test_failed_schedule_updates_the_open_issue(self):
        log = run("Fuzz", "failure", "main", "schedule", "https://x/run/2", open_issue="7")
        self.assertIn("issue edit 7", log)

    def test_success_closes_the_open_issue(self):
        log = run("Rust", "success", "main", "push", "https://x/run/3", open_issue="7")
        self.assertIn("issue close 7", log)

    def test_pull_request_and_feature_branch_runs_are_ignored(self):
        self.assertEqual(run("Rust", "failure", "feat", "pull_request", "u"), "")
        self.assertEqual(run("Rust", "failure", "feat", "push", "u"), "")


if __name__ == "__main__":
    unittest.main()
