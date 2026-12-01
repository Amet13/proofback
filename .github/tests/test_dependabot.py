"""Dependabot sends one weekly pull request for every ecosystem (#40).

Every `updates` entry must belong to the `weekly` multi-ecosystem group with
`patterns: ["*"]` and no schedule or groups of its own, keep a 7-day cooldown, and
keep the rules it had before the move: Cargo minor and patch only, and the
`@types/vscode` ignore. The file is also valid against
https://json.schemastore.org/dependabot-2.0.json (checked when it was written; CI
stays offline).
"""
import pathlib
import unittest

import yaml

CONFIG = pathlib.Path(__file__).resolve().parents[1] / "dependabot.yml"


class DependabotConfig(unittest.TestCase):
    def setUp(self):
        self.cfg = yaml.safe_load(CONFIG.read_text())

    def test_one_weekly_group(self):
        groups = self.cfg["multi-ecosystem-groups"]
        self.assertEqual(list(groups), ["weekly"])
        self.assertEqual(groups["weekly"]["schedule"], {"interval": "weekly", "day": "monday"})

    def test_every_entry_is_in_the_weekly_group(self):
        for entry in self.cfg["updates"]:
            with self.subTest(entry=entry["package-ecosystem"]):
                self.assertEqual(entry.get("multi-ecosystem-group"), "weekly")
                self.assertEqual(entry.get("patterns"), ["*"])
                self.assertNotIn("schedule", entry)
                self.assertNotIn("groups", entry)
                self.assertEqual(entry.get("cooldown", {}).get("default-days"), 7)

    def test_ecosystems_and_folders_are_unchanged(self):
        seen = set()
        for entry in self.cfg["updates"]:
            dirs = entry.get("directories") or [entry["directory"]]
            seen |= {(entry["package-ecosystem"], d) for d in dirs}
        self.assertEqual(
            seen,
            {("github-actions", "/"), ("cargo", "/"), ("npm", "/tools"), ("npm", "/integrations/vscode")},
        )

    def test_previous_rules_are_kept(self):
        by = {e["package-ecosystem"]: e for e in self.cfg["updates"]}
        self.assertIn(
            {"dependency-name": "*", "update-types": ["version-update:semver-major"]},
            by["cargo"].get("ignore", []),
        )
        self.assertIn({"dependency-name": "@types/vscode"}, by["npm"].get("ignore", []))


if __name__ == "__main__":
    unittest.main()
