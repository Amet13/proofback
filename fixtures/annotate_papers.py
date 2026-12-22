#!/usr/bin/env python3
"""Mark random spans in the real papers under `fixtures/paper-*`, for the accuracy test.

    python3 fixtures/annotate_papers.py      # needs latexmk and `pip install pymupdf`

For each paper it picks spans of 1 to 9 words in the body, colours each one in a copy of
the source, and reads from that PDF where the span was printed. The highlights are then
drawn on the unchanged PDF with PyMuPDF. So the truth comes from TeX itself, not from
anything proofback does. Writes `fixtures/papers/<name>-pymupdf/`.
"""
import json
import os
import random
import re
import shutil
import subprocess
import tempfile

import pymupdf as fitz

ROOT = os.path.dirname(os.path.abspath(__file__))
PAPERS = ["paper-mistral", "paper-dpo", "paper-mixtral"]
SPANS = 90
# Where a colour group cannot go: verbatim and display maths.
SKIP = ("equation", "align", "verbatim", "lstlisting", "algorithm", "algorithmic", "tikzpicture",
        "thebibliography", "gather", "multline", "eqnarray")


def build(directory):
    env = dict(os.environ, SOURCE_DATE_EPOCH="0", FORCE_SOURCE_DATE="1")
    subprocess.run(["latexmk", "-pdf", "-bibtex-", "-synctex=1", "-interaction=nonstopmode", "main.tex"],
                   cwd=directory, env=env, check=True, capture_output=True)


def balanced(text):
    depth = 0
    for c in re.sub(r"\\[{}$]", "", text):
        depth += {"{": 1, "}": -1}.get(c, 0)
        if depth < 0:
            return False
    return (depth == 0 and len(re.findall(r"(?<!\\)\$", text)) % 2 == 0
            and text.count("\\(") == text.count("\\)"))


def candidates(lines):
    """(line index, start, end) of every run of 1 to 9 words of body prose."""
    inside, body = 0, False
    for i, line in enumerate(lines):
        if "\\begin{document}" in line:
            body = True
            continue
        if re.search(r"\\end\{document\}|\\bibliography\{|\\appendix", line):
            break
        opened = len(re.findall(r"\\begin\{(?:%s)\*?\}" % "|".join(SKIP), line))
        closed = len(re.findall(r"\\end\{(?:%s)\*?\}" % "|".join(SKIP), line))
        was, inside = inside, inside + opened - closed
        code = re.split(r"(?<!\\)%", line)[0]
        if not body or was or opened or len(code.split()) < 4 or re.match(
                r"\s*\\(newcommand|renewcommand|def|usepackage|includegraphics|label|url|vspace|hspace)", code):
            continue
        words = list(re.finditer(r"\S+", code))
        for a in range(len(words)):
            for n in range(1, 10):
                if a + n > len(words):
                    break
                start, end = words[a].start(), words[a + n - 1].end()
                edge = r"[(“`']*[A-Za-z0-9-]+[.,;:)'’]*"
                if (re.fullmatch(edge, words[a].group()) and re.fullmatch(edge, words[a + n - 1].group())
                        and balanced(code[start:end])
                        and "\\verb" not in code and "[" not in code[start:end]):
                    yield i, start, end


def pick(lines, rng):
    by_length = {}
    for c in candidates(lines):
        by_length.setdefault(len(lines[c[0]][c[1]:c[2]].split()), []).append(c)
    chosen = []
    while len(chosen) < SPANS and by_length:
        n = rng.choice(sorted(by_length))
        c = by_length[n].pop(rng.randrange(len(by_length[n])))
        if not by_length[n]:
            del by_length[n]
        if all(c[0] != o[0] or c[2] < o[1] - 1 or c[1] > o[2] + 1 for o in chosen):
            chosen.append(c)
    return sorted(chosen)


def colored(lines, spans):
    out = list(lines)
    for k, (i, start, end) in reversed(list(enumerate(spans))):
        line = out[i]
        out[i] = (line[:start] + "\\leavevmode{\\color[RGB]{1,%d,2}" % (k + 1)
                  + line[start:end] + "}" + line[end:])
    return out


def rects_of(pdf, count):
    """For each span: (page, one rectangle per printed line) of its coloured text."""
    found = [dict() for _ in range(count)]
    for page in fitz.open(pdf):
        for block in page.get_text("dict")["blocks"]:
            for n, line in enumerate(block.get("lines", [])):
                for span in line["spans"]:
                    rgb = span["color"]
                    k = (rgb >> 8 & 255) - 1
                    if rgb >> 16 == 1 and rgb & 255 == 2 and 0 <= k < count and span["text"].strip():
                        key = (page.number, round(span["origin"][1]))
                        r = fitz.Rect(span["bbox"])
                        found[k][key] = found[k][key] | r if key in found[k] else r
    return found


def mark(name, seed):
    project = os.path.join(ROOT, name)
    lines = open(os.path.join(project, "main.tex"), encoding="utf-8").read().split("\n")
    spans = pick(lines, random.Random(seed))
    build(project)
    with tempfile.TemporaryDirectory() as tmp:
        copy = os.path.join(tmp, name)
        shutil.copytree(project, copy)
        while True:
            with open(os.path.join(copy, "main.tex"), "w", encoding="utf-8") as f:
                f.write("\n".join(colored(lines, spans)))
            try:
                build(copy)
                break
            except subprocess.CalledProcessError:
                # A colour group some macro cannot take: leave the marks of that line out.
                log = open(os.path.join(copy, "main.log"), encoding="latin-1").read()
                bad = re.search(r"^l\.(\d+) ", log, re.M)
                kept = [c for c in spans if not bad or c[0] != int(bad.group(1)) - 1]
                if len(kept) == len(spans):
                    raise
                spans = kept
                for extra in os.listdir(copy):
                    if extra.endswith((".aux", ".out", ".fls", ".fdb_latexmk")):
                        os.remove(os.path.join(copy, extra))
        rects = rects_of(os.path.join(copy, "main.pdf"), len(spans))

    clean = fitz.open(os.path.join(project, "main.pdf"))
    items = []
    for (i, start, end), found in zip(spans, rects):
        pages = {page for page, _ in found}
        if len(pages) != 1:
            continue
        page = clean[pages.pop()]
        boxes = [found[key] for key in sorted(found)]
        # The colour must not have moved the text: the clean page prints the first word there.
        first = re.sub(r"\W", "", lines[i][start:end].split()[0])[:4]
        if first not in re.sub(r"\W", "", page.get_textbox(boxes[0] + (-1, 1, 1, -1))):
            continue
        annot = page.add_highlight_annot(quads=[r.quad for r in boxes])
        annot.set_info(title="Reviewer 1", content="")
        annot.update()
        items.append({
            "annotation": {"page": page.number + 1, "rect": None},
            "file": "main.tex",
            "line": i + 1,
            "column": start + 1,
            "end_line": i + 1,
            "end_column": end + 1,
            "kind": "highlight",
        })
        items[-1]["annotation"] = {"nm": annot.info["id"] + f"-{len(items)}"}
        clean.xref_set_key(annot.xref, "NM", fitz.get_pdf_str(items[-1]["annotation"]["nm"]))

    out = os.path.join(ROOT, "papers", f"{name}-pymupdf")
    os.makedirs(out, exist_ok=True)
    clean.set_metadata({})
    clean.save(os.path.join(out, "review.pdf"), garbage=3, deflate=True, no_new_id=True)
    with open(os.path.join(out, "truth.json"), "w", encoding="utf-8") as f:
        json.dump({"items": items}, f, indent=1)
        f.write("\n")
    with open(os.path.join(out, "manifest.toml"), "w", encoding="utf-8") as f:
        f.write(f'app = "PyMuPDF"\napp_version = "{fitz.VersionBind}"\nos = "Linux"\n'
                f'project = "{name}"\ncommit = "0000000"\nlicense = "CC-BY-4.0"\n')
    for extra in os.listdir(project):
        if extra.endswith((".aux", ".log", ".fls", ".fdb_latexmk", ".out", ".blg")):
            os.remove(os.path.join(project, extra))
    print(f"{name}: {len(items)} marks")


if __name__ == "__main__":
    for number, paper in enumerate(PAPERS):
        mark(paper, 100 + number)
