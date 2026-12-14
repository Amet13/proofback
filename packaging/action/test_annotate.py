"""Tests for annotate.py."""
import unittest

import annotate


def item(status="open", body="Fix this", file="ch3.tex", line=12, end=12):
    return {
        "id": "pb_abcdefgh",
        "kind": "comment",
        "status": status,
        "body": body,
        "target": {"file": file, "line": line, "end_line": end},
    }


class AnnotateTest(unittest.TestCase):
    def test_open_items_only(self):
        doc = {"items": [item(), item(status="done"), item(status="discuss")]}
        self.assertEqual(len(annotate.annotations(doc)), 2)

    def test_format_and_range(self):
        (line,) = annotate.annotations({"items": [item(end=14)]})
        self.assertEqual(
            line,
            "::warning file=ch3.tex,line=12,title=proofback review item,endLine=14::pb_abcdefgh: Fix this",
        )

    def test_prefix(self):
        (line,) = annotate.annotations({"items": [item()]}, "paper")
        self.assertIn("file=paper/ch3.tex,", line)

    def test_untrusted_text_cannot_start_a_command(self):
        (line,) = annotate.annotations({"items": [item(body="a\n::error::boom 100%", file="a,b:c.tex")]})
        self.assertEqual(line.count("\n"), 0)
        self.assertIn("file=a%2Cb%3Ac.tex,", line)
        self.assertTrue(line.endswith("a ::error::boom 100%25"))
        self.assertTrue(line.startswith("::warning "))

    def test_items_without_target_and_limit(self):
        no_target = item()
        del no_target["target"]
        self.assertEqual(annotate.annotations({"items": [no_target]}), [])
        many = {"items": [item() for _ in range(80)]}
        self.assertEqual(len(annotate.annotations(many)), annotate.LIMIT)


if __name__ == "__main__":
    unittest.main()
