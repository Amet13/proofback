# proofback (npm)

The proofback engine compiled to WebAssembly, for Node 20+. It maps reviewer
feedback on a PDF to the exact line of your LaTeX source. Everything runs locally.

Install from the latest GitHub Release (it is not published to the npm registry):

```bash
npm install https://github.com/Amet13/proofback/releases/latest/download/proofback-node.tgz
npx proofback import review.pdf --synctex main.synctex.gz
```

This writes `.proofback/rounds/<round>.json`, which the
[native CLI](https://github.com/Amet13/proofback/releases) reads too. The native CLI
adds triage, the MCP server, sync and apply.

```js
const pb = require('proofback');
await pb.load();
const round = pb.importReview(pdfBytes, { synctex, sources: { 'main.tex': text }, round: 'r1' });
```

## Locator

`locate` answers "where in the source does this place in the PDF come from?",
without a review round and without writing anything:

```js
const results = pb.locate(pdfBytes, {
  synctex,                                  // optional; without it, text-only search
  sources: { 'main.tex': text },
  queries: [
    { page: 3, rect: [72, 640, 300, 652] },  // PDF points, origin bottom-left
    { page: 5, text: 'the estimator is robust' },
  ],
});
// [{ file: 'main.tex', line: 41, column: 18, end_line: 41, end_column: 24,
//    confidence: 'exact', reason: '...' }, { confidence: 'page', reason: '...' }]
```

A query needs `rect`, `text` or both. A result with confidence `page` has no `file` or
`line`. Lines and columns are 1-based, columns count Unicode code points, and
`end_column` is exclusive. When proofback is not sure, it says `line` or `page`
rather than guessing. Schema:
<https://amet13.github.io/proofback/schema/locate-v1.json>. An invalid query throws.

See <https://amet13.github.io/proofback/>.
