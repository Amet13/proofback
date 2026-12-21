// Checks for the design tokens shared with overfull (site/tokens.shared.css):
// 1. the file matches the recorded SHA-256 unless the version in its first comment
//    changed (then update RECORD here and the copy in overfull together);
// 1b. pipeline.shared.css (the design system shared by the three tool sites and the hub site) matches its
//     recorded hash unless its version changed (then update RECORD_PIPELINE and the
//     copies in overfull, paperlock and paper-pipeline together);
// 2. WCAG 2.2 AA contrast (4.5:1) of every status colour on the proofback surfaces
//    where status text appears, in both themes;
// 3. the self-hosted font payload stays under 150 KB.
import { createHash } from 'node:crypto';
import { readFile, readdir, stat } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const site = fileURLToPath(new URL('../site/', import.meta.url));
const RECORD = {
  version: 'v2',
  sha256: '9da470c53bbb752b8b9a1a124394c4f734ebda7e031b049946751f3559b3d756',
};
const RECORD_PIPELINE = {
  version: 'v6',
  sha256: '79cc925d5ee0217c55cf260a30bb77b00a1a2c2e8b937667a7ad352558359cdb',
};
const failures = [];

// 1. Version and hash.
const text = await readFile(site + 'tokens.shared.css', 'utf8');
const version = /^\/\* shared tokens (v\d+)\b/.exec(text)?.[1];
const sha = createHash('sha256').update(text).digest('hex');
if (!version) failures.push('tokens.shared.css must start with "/* shared tokens vN"');
else if (version !== RECORD.version) {
  failures.push(`tokens.shared.css is ${version}, the record says ${RECORD.version}: update RECORD in tools/tokens-check.mjs (and the copy in overfull)`);
} else if (sha !== RECORD.sha256) {
  failures.push(`tokens.shared.css changed without a version change (sha256 ${sha}); bump "shared tokens ${version}" and change overfull's copy too`);
}

// 1b. Pipeline design system.
const pipeline = await readFile(site + 'pipeline.shared.css', 'utf8');
const pVersion = /^\/\* paper pipeline design system (v\d+)\b/.exec(pipeline)?.[1];
const pSha = createHash('sha256').update(pipeline).digest('hex');
if (!pVersion) failures.push('pipeline.shared.css must start with "/* paper pipeline design system vN"');
else if (pVersion !== RECORD_PIPELINE.version) failures.push(`pipeline.shared.css is ${pVersion}, the record says ${RECORD_PIPELINE.version}: update RECORD_PIPELINE here and the copies in overfull, paperlock and paper-pipeline`);
else if (pSha !== RECORD_PIPELINE.sha256) failures.push(`pipeline.shared.css changed without a version change (sha256 ${pSha}); bump the version and change all four repositories together`);
for (const page of ['index.html', '404.html', 'app/index.html']) {
  const html = await readFile(site + page, 'utf8');
  if (!html.includes('data-tool="proofback"') || !html.includes('class="pl-bar"')) failures.push(`${page} must set data-tool and carry the pipeline bar`);
}

// 2. Contrast. Values are read from the CSS so the check follows the files.
const block = (css, selector) => {
  const i = css.indexOf(selector);
  if (i < 0) throw new Error(`missing ${selector}`);
  const body = css.slice(css.indexOf('{', i) + 1);
  let depth = 1, end = 0;
  for (; end < body.length && depth; end++) depth += body[end] === '{' ? 1 : body[end] === '}' ? -1 : 0;
  return Object.fromEntries([...body.slice(0, end).matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6})/gi)].map((m) => [m[1], m[2]]));
};
const styles = await readFile(site + 'styles.css', 'utf8');
const pl = { light: block(pipeline, ':root {'), dark: block(pipeline, ':root[data-theme="dark"]') };
const shared = { light: block(text, ':root {'), dark: block(text, ':root[data-theme="dark"]') };
const own = { light: block(styles, ':root {'), dark: { ...block(styles, ':root {'), ...block(styles, ':root[data-theme="dark"]') } };
// --bg is the shared page colour (pipeline.shared.css).
own.light['--bg'] = pl.light['--pl-bg'];
own.dark['--bg'] = pl.dark['--pl-bg'];
const editor = block(styles, '.pane-src, .term, .install li');

const lum = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };

const STATUS = ['--ok', '--warn', '--error', '--info'];
const rows = [];
for (const theme of ['light', 'dark']) {
  for (const surface of ['--bg', '--paper', '--ed-bg']) {
    // Editor surfaces take the editor set in both themes.
    const colours = surface === '--ed-bg' ? editor : shared[theme];
    for (const token of STATUS) {
      const r = ratio(colours[token], own[theme][surface]);
      // Status text never sits on the PDF page in the dark theme (--paper is the
      // light page there); that pair is reported, not required.
      const required = !(theme === 'dark' && surface === '--paper');
      rows.push(`${theme.padEnd(5)} ${token.padEnd(8)} on ${surface.padEnd(7)} ${r.toFixed(2)}${r < 4.5 ? (required ? '  FAIL' : '  (not used)') : ''}`);
      if (required && r < 4.5) failures.push(`${theme}: ${token} on ${surface} is ${r.toFixed(2)}:1, under 4.5:1`);
    }
  }
}
console.log(rows.join('\n'));

// 3. Font payload.
const fonts = site + 'fonts/';
let bytes = 0;
for (const f of await readdir(fonts)) if (f.endsWith('.woff2')) bytes += (await stat(fonts + f)).size;
console.log(`font payload ${(bytes / 1000).toFixed(1)} KB`);
if (bytes >= 150_000) failures.push(`font payload ${bytes} bytes is over 150 KB`);

if (failures.length) { console.error(failures.join('\n')); process.exit(1); }
console.log('shared tokens check passed');
