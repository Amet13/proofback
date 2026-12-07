"""release-level.sh picks none, patch or minor from CHANGELOG.md and the changed files."""
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[1] / "scripts" / "release-level.sh"


def level(changelog, changed_file="crates/a.rs", tag=True):
    with tempfile.TemporaryDirectory() as tmp:
        d = pathlib.Path(tmp)
        git = lambda *a: subprocess.run(["git", "-C", tmp, *a], check=True, capture_output=True)
        git("init", "-q")
        git("config", "user.email", "t@t")
        git("config", "user.name", "t")
        (d / "CHANGELOG.md").write_text(changelog)
        git("add", "-A")
        git("commit", "-qm", "one")
        if tag:
            git("tag", "v1.0.0")
        (d / "crates").mkdir(exist_ok=True)
        (d / changed_file).parent.mkdir(parents=True, exist_ok=True)
        (d / changed_file).write_text("x")
        git("add", "-A")
        git("commit", "-qm", "two")
        out = subprocess.run(["bash", str(SCRIPT), str(d / "CHANGELOG.md"), "v1.0.0" if tag else ""],
                             cwd=tmp, check=True, capture_output=True, text=True)
        return out.stdout.strip()


FIXED = "# Changelog\n\n## Unreleased\n\n### Fixed\n\n- A fix.\n\n## 1.0.0\n\n- old\n"
ADDED = "# Changelog\n\n## Unreleased\n\n### Added\n\n- A feature.\n\n## 1.0.0\n\n- old\n"
EMPTY = "# Changelog\n\n## Unreleased\n\n## 1.0.0\n\n- old\n"


class ReleaseLevel(unittest.TestCase):
    def test_fixed_only_is_patch(self):
        self.assertEqual(level(FIXED), "patch")

    def test_added_is_minor(self):
        self.assertEqual(level(ADDED), "minor")

    def test_empty_unreleased_is_none(self):
        self.assertEqual(level(EMPTY), "none")

    def test_docs_only_change_is_none(self):
        self.assertEqual(level(FIXED, "docs/x.md"), "none")

    def test_old_entries_do_not_count(self):
        self.assertEqual(level(EMPTY), "none")


if __name__ == "__main__":
    unittest.main()
