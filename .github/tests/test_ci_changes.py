"""`.github/scripts/ci-changes.sh` picks the CI jobs a commit needs.

Each case builds a throwaway git repository with one commit that changes the
given paths, and checks which jobs the script turns on.
"""
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[1] / "scripts" / "ci-changes.sh"
JOBS = ("rust", "deps", "fixtures", "fuzz", "perf", "vscode")


def run(args, cwd):
    return subprocess.run(args, cwd=cwd, check=True, capture_output=True, text=True).stdout


def selected(paths):
    with tempfile.TemporaryDirectory() as d:
        run(["git", "init", "-q"], d)
        run(["git", "-c", "user.email=ci@example.invalid", "-c", "user.name=ci", "commit", "-q", "--allow-empty", "-m", "base"], d)
        base = run(["git", "rev-parse", "HEAD"], d).strip()
        for p in paths:
            f = pathlib.Path(d, p)
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_text("x\n")
        run(["git", "add", "-A"], d)
        run(["git", "-c", "user.email=ci@example.invalid", "-c", "user.name=ci", "commit", "-q", "-m", "change"], d)
        out = run(["bash", str(SCRIPT), base, "HEAD"], d)
    flags = dict(line.split("=", 1) for line in out.split())
    return {k for k in JOBS if flags[k] == "true"}


class CiChanges(unittest.TestCase):
    def test_documentation_alone_runs_nothing(self):
        self.assertEqual(selected(["README.md", "docs/PLAN.md", "CHANGELOG.md"]), set())

    def test_rust_code(self):
        self.assertEqual(selected(["crates/proofback-anchor/src/lib.rs"]), {"rust", "perf"})

    def test_parser_crates_also_fuzz(self):
        self.assertEqual(selected(["crates/proofback-synctex/src/lib.rs"]), {"rust", "fuzz", "perf"})

    def test_dependencies(self):
        self.assertEqual(selected(["Cargo.lock"]), {"rust", "deps", "fuzz", "perf"})

    def test_fixtures(self):
        self.assertEqual(selected(["fixtures/thesis-basic/main.tex"]), {"rust", "fixtures"})

    def test_vscode_alone(self):
        self.assertEqual(selected(["integrations/vscode/package.json"]), {"vscode"})

    def test_workflow_or_script_runs_everything(self):
        self.assertEqual(selected([".github/workflows/rust.yml"]), set(JOBS))
        self.assertEqual(selected([".github/scripts/ci-changes.sh"]), set(JOBS))

    def test_unknown_base_runs_everything(self):
        for base in ("", "0" * 40):
            out = run(["bash", str(SCRIPT), base, "HEAD"], SCRIPT.parent)
            self.assertTrue(all(line.endswith("=true") for line in out.split()), out)


if __name__ == "__main__":
    unittest.main()
