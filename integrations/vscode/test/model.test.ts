import { test } from 'node:test';
import * as assert from 'node:assert';
import { codePointColumnToUtf16, escapeMarkdown, groupByFile, label, parseList } from '../src/model';

const json = JSON.stringify({
  items: [
    { id: 'pb_a', round: 'r', kind: 'replace', status: 'open', confidence: 'exact', anchor_state: 'anchored', file: 'b.tex', line: 9, column: 3, untrusted_reviewer_text: { note: '', body: 'x\u001b[31m\nnew line' } },
    { id: 'pb_b', round: 'r', kind: 'comment', status: 'done', confidence: 'line', anchor_state: 'anchored', file: 'a.tex', line: 2, untrusted_reviewer_text: { note: '', body: 'ok' } },
    { id: 'pb_c', round: 'r', kind: 'figure', status: 'open', confidence: 'page', anchor_state: 'anchored', page: 4, untrusted_reviewer_text: { note: '', body: '' } },
  ],
});

test('parses and groups items', () => {
  const items = parseList(json);
  assert.strictEqual(items.length, 3);
  const open = groupByFile(items, false);
  assert.deepStrictEqual(open.map(([f]) => f), ['b.tex', '(not located)']);
  assert.strictEqual(groupByFile(items, true)[0][0], 'a.tex');
  assert.throws(() => parseList('{"nope": 1}'));
});

test('labels drop control characters', () => {
  const items = parseList(json);
  assert.strictEqual(label(items[0]), 'x [31m new line');
  assert.strictEqual(label(items[2]), '(no note)');
});

test('columns convert from code points to UTF-16', () => {
  assert.strictEqual(codePointColumnToUtf16('abc', 3), 2);
  assert.strictEqual(codePointColumnToUtf16('𝑥 = strong', 5), 5);
});

test('markdown is escaped', () => {
  assert.strictEqual(escapeMarkdown('[click](javascript:x)'), '\\[click\\]\\(javascript:x\\)');
});

test('reads the location object of output schema 2', () => {
  const v2 = JSON.stringify({
    tool: 'proofback',
    schema_version: 2,
    items: [
      { id: 'pb_d', round: 'r', kind: 'replace', status: 'open', confidence: 'exact', anchor_state: 'anchored', location: { file: 'c.tex', line: 7, column: 2, end_line: 7, end_column: 9, page: 3 }, untrusted_reviewer_text: { note: '', body: 'y' } },
      { id: 'pb_e', round: 'r', kind: 'figure', status: 'open', confidence: 'page', anchor_state: 'anchored', location: { page: 5 }, untrusted_reviewer_text: { note: '', body: '' } },
      { id: 'pb_f', round: 'r', kind: 'comment', status: 'open', confidence: 'exact', anchor_state: 'anchored', location: { file: 42, line: 'x' }, untrusted_reviewer_text: { note: '', body: '' } },
    ],
  });
  const items = parseList(v2);
  assert.strictEqual(items[0].file, 'c.tex');
  assert.strictEqual(items[0].line, 7);
  assert.strictEqual(items[0].end_column, 9);
  assert.strictEqual(items[1].file, undefined);
  assert.strictEqual(items[1].page, 5);
  // Wrongly typed fields are ignored, not trusted.
  assert.strictEqual(items[2].file, undefined);
  assert.strictEqual(items[2].line, undefined);
  assert.deepStrictEqual(groupByFile(items, false).map(([f]) => f), ['c.tex', '(not located)']);
});
