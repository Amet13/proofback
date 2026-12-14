#!/usr/bin/env python3
"""Print GitHub workflow-command annotations for open review items.

Reads the JSON of `proofback list --json` and writes one `::warning` line per
open or discuss item that has a source location. Reviewer text is untrusted, so
every value is escaped and no text can start another workflow command.
"""
import json
import posixpath
import sys

LIMIT = 50
OPEN = {"open", "discuss"}


def esc_data(s):
    return s.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def esc_prop(s):
    return esc_data(s).replace(":", "%3A").replace(",", "%2C")


def annotations(doc, prefix=""):
    out = []
    for item in doc.get("items", []):
        if item.get("status") not in OPEN:
            continue
        t = item.get("target")
        if not t:
            continue
        body = " ".join(str(item.get("body", "")).split())
        if len(body) > 200:
            body = body[:199] + "…"
        path = posixpath.normpath(posixpath.join(prefix, t["file"])) if prefix else t["file"]
        msg = f"{item.get('id', '')}: {body or item.get('kind', 'review item')}"
        props = f"file={esc_prop(path)},line={int(t['line'])},title={esc_prop('proofback review item')}"
        end = int(t.get("end_line", t["line"]))
        if end > int(t["line"]):
            props += f",endLine={end}"
        out.append(f"::warning {props}::{esc_data(msg)}")
        if len(out) >= LIMIT:
            break
    return out


def main(argv):
    path = argv[1]
    prefix = argv[2] if len(argv) > 2 and argv[2] not in ("", ".") else ""
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    for line in annotations(doc, prefix):
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
