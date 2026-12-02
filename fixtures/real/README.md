# Real-world review PDFs

PDFs that people annotated in real PDF applications (Acrobat, Preview, Zotero,
Okular, tablet apps). The accuracy test (`crates/proofback-corpus/tests/accuracy.rs`,
`real_world_set`) imports each one and reports its metrics separately from the
synthetic corpus, per application. The set is empty until the first donation arrives.

## Donation rules

- **Opt-in.** Only PDFs whose annotator agreed to donate them. Never a review someone
  sent you in confidence.
- **Anonymised.** Only annotate the built PDFs of the fixture projects in
  `fixtures/` (for example `fixtures/thesis-basic/main.pdf`), never a real
  manuscript. Annotation authors must be empty or `Reviewer 1`, `Reviewer 2`, …; the
  document metadata (`/Author`, XMP `dc:creator`) must name nobody. Remove anything
  personal from note text.
- **Licensed CC BY 4.0.** By adding a directory here you license its files under
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), like the other fixtures.

## Layout

One directory per annotated PDF, named `<project>-<app>-<n>`, for example
`thesis-basic-acrobat-1`:

```
fixtures/real/thesis-basic-acrobat-1/
  review.pdf       the annotated PDF, as the application saved it
  manifest.toml    where it came from
  truth.json       what each annotation refers to
```

`manifest.toml` (every field is required):

```toml
app = "Adobe Acrobat Reader"
app_version = "2026.001"
os = "Windows 11"
project = "thesis-basic"      # the directory under fixtures/ the PDF was built from
commit = "fba95d5"            # the commit of those sources
license = "CC-BY-4.0"
```

`truth.json` gives, for each annotation, the source range a careful human would
pick. The location fields have the units of `Target` in `proofback-model`: 1-based
lines, 1-based columns in Unicode code points, `end_column` exclusive (the column
after the last character). For an insertion point, the start equals the end.

```json
{
  "items": [
    {
      "annotation": { "nm": "a7f3c2e0" },
      "file": "chapters/method.tex",
      "line": 41, "column": 18, "end_line": 41, "end_column": 24,
      "kind": "replace"
    },
    {
      "annotation": { "page": 3, "rect": [72.0, 600.5, 90.0, 618.5] },
      "file": "chapters/intro.tex",
      "line": 12, "column": 1, "end_line": 12, "end_column": 1,
      "kind": "comment"
    }
  ]
}
```

`annotation` identifies the annotation by its `/NM` when the application wrote one,
otherwise by its page and `/Rect` (within one point). `kind` is one of `comment`,
`question`, `delete`, `insert`, `replace`, `highlight`, `figure`, `math`, `general`.

## Check before you commit

```bash
cargo xtask real-check fixtures/real/thesis-basic-acrobat-1
```

It checks that the manifest parses, the PDF opens, the truth file has the right
format and names existing annotations, and that no author name is left in the
metadata or the annotations. Then run the test:

```bash
PROOFBACK_REQUIRE_PDFIUM=1 cargo test -p proofback-corpus --test accuracy real_world_set -- --nocapture
```

## Wanted

At least 20 annotations per application, mixing highlights, strike-outs, carets and
sticky notes, on `fixtures/thesis-basic/main.pdf`, from: Adobe Acrobat Reader, macOS
Preview, Zotero, Okular, and one tablet application. v1.0 needs at least 100 items
from at least 4 applications before the exact-range gate applies to it.
