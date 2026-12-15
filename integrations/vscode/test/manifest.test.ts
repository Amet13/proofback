import { test } from 'node:test';
import * as assert from 'node:assert';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

// Compiled to out/test/, so the package root is two levels up.
const root = join(__dirname, '..', '..');
const pkg = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const source = readFileSync(join(root, 'src', 'extension.ts'), 'utf8');

const contributed: string[] = pkg.contributes.commands.map((c: { command: string }) => c.command);
const registered = [...source.matchAll(/registerCommand\('([^']+)'/g)].map((m) => m[1]);
// Internal: invoked by tree items, deliberately not in the command palette.
const internal = ['proofback.reveal'];

test('every contributed command is registered', () => {
  for (const c of contributed) assert.ok(registered.includes(c), `${c} is contributed but never registered`);
});

test('every registered command is contributed or internal', () => {
  for (const c of registered) assert.ok(contributed.includes(c) || internal.includes(c), `${c} is registered but not in package.json`);
});

test('menus only reference contributed commands', () => {
  for (const entries of Object.values(pkg.contributes.menus) as { command: string }[][]) {
    for (const e of entries) assert.ok(contributed.includes(e.command), `menu uses unknown command ${e.command}`);
  }
});

test('commands are namespaced and the entry point is built to out/', () => {
  for (const c of contributed) assert.match(c, /^proofback\./);
  assert.strictEqual(pkg.main, './out/src/extension.js');
});

test('marketplace listing metadata is complete', () => {
  for (const key of ['icon', 'homepage', 'repository', 'license', 'publisher', 'description']) assert.ok(pkg[key], `package.json needs ${key}`);
  assert.ok(pkg.bugs?.url, 'package.json needs bugs.url');
  assert.ok(existsSync(join(root, pkg.icon)), `icon file ${pkg.icon} is missing`);
  assert.ok(pkg.keywords.length >= 5 && pkg.keywords.length <= 30);
});
