#!/usr/bin/env node
// Scout for code that may no longer be needed. Read-only, no dependencies.
//
//   node scripts/scout-unused.mjs [--out <dir>] [--keep <file>]
//        [--desktop <dir>] [--mobile <dir>] [--adapters <dir>]
//   (also --out=<dir> and so on; npm run scout:unused -- …)
//
// What the apps use of the core is seen only with their repositories at hand
// (aperio-cal/desktop, aperio-cal/mobile): `--desktop` and `--mobile` name a checkout of
// each, whose files are read as if they stood in a folder of that name. Without them much of
// `shared/`, of the texts and of the host's calls looks unused. What the adapters use is seen
// the same way: `--adapters` names a folder that holds a checkout of each (aperio-cal/<name>).
//
// A crude name search over the tracked files: it lists CANDIDATES, never
// verdicts. Every hit still needs a look (platform files, wasm/UniFFI names in
// camelCase, Tauri commands invoked by string, dynamic i18n keys, cfg features
// and serde fields all fool a name search). The cleanup routine in TODO.md
// says how a round runs.
//
// Output (default `target/scout-unused/`): one JSON file per search, written
// every run (an empty list when nothing is left), plus `summary.json`. Each
// candidate carries a `key` that does not move with line numbers; a `--keep`
// file (a JSON array of keys) holds what a past round looked at and kept on
// purpose, so the next round sees only what is new. The project's own is
// `scripts/scout-unused.keep.json`.

import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const fail = (message) => {
  console.error(`${message}\nusage: node scripts/scout-unused.mjs [--out <dir>] [--keep <file>] [--desktop <dir>] [--mobile <dir>] [--adapters <dir>]`);
  process.exit(2);
};
const options = {};
const args = process.argv.slice(2);
for (let i = 0; i < args.length; i++) {
  const m = args[i].match(/^--(out|keep|desktop|mobile|adapters)(?:=(.*))?$/);
  if (!m) fail(`unknown argument: ${args[i]}`);
  const value = m[2] ?? args[++i];
  if (!value || value.startsWith('--')) fail(`--${m[1]} needs a path`);
  options[m[1]] = value;
}
const OUT = options.out ?? join(ROOT, 'target', 'scout-unused');
const KEEP = options.keep;
if (KEEP && !existsSync(KEEP)) fail(`--keep: ${KEEP} does not exist`);
const kept = new Set(KEEP ? JSON.parse(readFileSync(KEEP, 'utf8')) : []);

// Neither this script nor a keep file is input: their names and patterns
// would count as uses of everything they mention. The checked-in keep file
// stays out even on a run without `--keep`, which lists everything.
const notInput = new Set(['scripts/scout-unused.mjs', 'scripts/scout-unused.keep.json']);
if (KEEP) notInput.add(relative(ROOT, resolve(KEEP)).split(sep).join('/'));
const tracked = (folder) =>
  execFileSync('git', ['-C', folder, 'ls-files'], { encoding: 'utf8' }).split('\n').filter(Boolean);
const ELSEWHERE = ['desktop', 'mobile', 'adapters'];
for (const it of ELSEWHERE) {
  if (!options[it]) console.warn(`without --${it}: what is used only there is listed too`);
}
const under = (name, folder) => tracked(folder).map((f) => `${name}/${f}`);
const adapters = () => {
  const has = (name) => existsSync(join(options.adapters, name, '.git'));
  const names = readdirSync(options.adapters).filter(has);
  if (names.length === 0) {
    fail(`no checkout in ${options.adapters}: --adapters names the folder they lie in`);
  }
  return names.flatMap((name) => under(`adapters/${name}`, join(options.adapters, name)));
};
const files = [
  ...tracked(ROOT),
  ...['desktop', 'mobile'].flatMap((app) => (options[app] ? under(app, options[app]) : [])),
  ...(options.adapters ? adapters() : []),
].filter((f) => !notInput.has(f));
const pathOf = (f) => {
  const from = ELSEWHERE.find((it) => f.startsWith(`${it}/`));
  return from ? join(options[from], f.slice(from.length + 1)) : join(ROOT, f);
};
const cache = new Map();
const read = (f) => {
  if (!cache.has(f)) {
    try {
      cache.set(f, readFileSync(pathOf(f), 'utf8'));
    } catch {
      cache.set(f, '');
    }
  }
  return cache.get(f);
};
const tokenCounts = (text, re) => {
  const counts = new Map();
  for (const m of text.matchAll(re)) counts.set(m[0], (counts.get(m[0]) ?? 0) + 1);
  return counts;
};
const camel = (snake) => snake.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());

const SEARCHES = [
  'ts-exports',
  'ts-unimported-files',
  'rust-pub-items',
  'tauri-commands-never-invoked',
  'phone-bridge-never-called',
  'host-calls-never-asked',
  'locale-keys',
  'allow-dead-code',
  'skipped-tests',
  'ts-suppressions',
  'npm-deps',
  'cargo-deps',
];
const results = Object.fromEntries(SEARCHES.map((search) => [search, []]));
const skipped = {};
const skip = (search, missing) => {
  skipped[search] = missing;
  console.warn(`${search}: skipped, ${missing} is missing`);
};
const add = (search, item) => {
  item.key = `${search}|${item.file ?? ''}|${item.name ?? ''}`;
  if (!kept.has(item.key)) results[search].push(item);
};

// ── TS exports nobody else names; files no production code imports ──────────
{
  const isTest = (f) => /(\.test\.|\.spec\.|test-setup|\/__tests__\/|\/tests?\/|\/testing\/)/.test(f);
  const codeExt = /\.(ts|tsx|js|mjs|cjs|kt|swift|rs|json|mdx|astro)$/;
  const tok = /[A-Za-z_$][A-Za-z0-9_$]*/g;
  const all = files.filter((f) => codeExt.test(f) && !f.endsWith('package-lock.json'));
  const counts = new Map(all.map((f) => [f, tokenCounts(read(f), tok)]));
  const ts = files.filter(
    (f) => /\.tsx?$/.test(f) && !f.startsWith('web/') && !f.includes('/generated/') && !f.endsWith('.d.ts') && !isTest(f),
  );
  const declared = /^export\s+(?:default\s+)?(?:declare\s+)?(?:async\s+)?(?:function\*?|const|let|var|class|abstract\s+class|type|interface|enum)\s+([A-Za-z_$][A-Za-z0-9_$]*)/gm;
  const listed = /^export\s+(?:type\s+)?\{([^}]*)\}(?!\s*from)/gm;
  for (const f of ts) {
    const text = read(f);
    const names = new Set([...text.matchAll(declared)].map((m) => m[1]));
    for (const m of text.matchAll(listed)) {
      for (const part of m[1].split(',')) {
        const name = part.trim().split(/\s+as\s+/).pop();
        if (name) names.add(name);
      }
    }
    for (const name of names) {
      if (name.length < 3) continue;
      const own = counts.get(f)?.get(name) ?? 0;
      let prod = 0;
      let test = 0;
      for (const [g, c] of counts) {
        if (g === f) continue;
        const k = c.get(name) ?? 0;
        if (k) isTest(g) ? (test += k) : (prod += k);
      }
      // Named again in its own file means it is used there; only the
      // `export` might be needless, which is not what this looks for.
      if (prod === 0 && own <= 1) {
        add('ts-exports', { file: f, name, kind: test === 0 ? 'unused' : 'test-only', tests: test });
      }
    }
  }
  const spec = /(?:from|import|require|vi\.mock|import\()\s*\(?\s*['"]([^'"]+)['"]/g;
  const imported = new Map();
  for (const f of all.filter((g) => /\.(ts|tsx|js|mjs|cjs)$/.test(g))) {
    for (const m of read(f).matchAll(spec)) {
      if (!/^(\.|@aperio|@\/|~)/.test(m[1])) continue;
      const k = `${basename(m[1]).replace(/\.(ts|tsx|js)$/, '')}|${isTest(f)}`;
      imported.set(k, (imported.get(k) ?? 0) + 1);
    }
  }
  const entry = new Set(['index', 'main', 'App', 'i18n', 'vite.config', 'vitest.config', 'metro.config']);
  for (const f of ts) {
    const b = basename(f).replace(/\.(ts|tsx)$/, '');
    if (entry.has(b) || /\.(ios|android|web|native)$/.test(b)) continue;
    if (!imported.get(`${b}|false`)) {
      add('ts-unimported-files', { file: f, name: '', importedByTests: imported.get(`${b}|true`) ?? 0 });
    }
  }
}

// ── Rust pub items nobody else names (snake and camelCase, all languages) ────
// The closing brace of the block that opens at `open`, skipping comments,
// strings and char literals (a lifetime is not a char literal).
function matchingBrace(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    const c = text[i];
    const next = text[i + 1];
    const word = (k) => /[A-Za-z0-9_]/.test(text[k] ?? '');
    if (c === '/' && next === '/') {
      const end = text.indexOf('\n', i);
      if (end < 0) break;
      i = end;
    } else if (c === '/' && next === '*') {
      const end = text.indexOf('*/', i + 2);
      if (end < 0) break;
      i = end + 1;
    } else if (c === 'r' && (next === '"' || next === '#') && (!word(i - 1) || (text[i - 1] === 'b' && !word(i - 2)))) {
      const raw = text.slice(i).match(/^r(#*)"/);
      if (!raw) continue;
      const end = text.indexOf(`"${raw[1]}`, i + raw[0].length);
      if (end < 0) break;
      i = end + raw[1].length;
    } else if (c === '"') {
      for (i++; i < text.length && text[i] !== '"'; i++) if (text[i] === '\\') i++;
    } else if (c === "'") {
      const literal = text.slice(i, i + 12).match(/^'(?:\\(?:u\{[0-9a-fA-F]+\}|.)|[^'\\])'/);
      if (literal) i += literal[0].length - 1;
    } else if (c === '{') {
      depth++;
    } else if (c === '}' && --depth === 0) {
      return i;
    }
  }
  return text.length - 1;
}
// [start, end) of every module gated on `test` (any visibility, further
// attributes, `cfg(all(test, …))`); not `cfg(not(test))`.
function testModules(text) {
  const ranges = [];
  const gated = /#\[cfg\(([^\]]*)\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g;
  for (const m of text.matchAll(gated)) {
    if (!/\btest\b/.test(m[1]) || /not\(\s*test/.test(m[1])) continue;
    if (ranges.length && m.index < ranges[ranges.length - 1][1]) continue; // nested
    ranges.push([m.index, matchingBrace(text, m.index + m[0].length - 1) + 1]);
  }
  return ranges;
}
{
  const tok = /[A-Za-z_][A-Za-z0-9_]*/g;
  const rs = files.filter((f) => f.endsWith('.rs'));
  // A test module kept in its own file (`#[cfg(test)] mod tests;`, or `all(test, …)`) is test
  // code wherever it lives, whatever it is called.
  const testFiles = new Set();
  for (const f of rs) {
    const own = /\/(mod|lib|main)\.rs$/.test(f) ? dirname(f) : f.slice(0, -3);
    for (const m of read(f).matchAll(/#\[cfg\((?:all\()?test\b[^\]]*\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g)) {
      testFiles.add(`${own}/${m[1]}.rs`);
      testFiles.add(`${own}/${m[1]}/mod.rs`);
    }
  }
  const isTest = (f) =>
    testFiles.has(f) || /(\/tests\/|\/benches\/|(^|\/|_)tests?\.rs$|\/test_support|\/testutil|\.test\.)/.test(f);
  const others = files.filter((f) => /\.(ts|tsx|kt|swift|toml|udl|h|m|mm|js|mjs)$/.test(f));
  const counts = new Map([...rs, ...others].map((f) => [f, tokenCounts(read(f), tok)]));
  const item = /^\s*pub(?:\([^)]*\))?\s+(?:async\s+)?(?:unsafe\s+)?(?:const\s+fn\s+|fn\s+|struct\s+|enum\s+|trait\s+|type\s+|const\s+|static\s+)([A-Za-z_][A-Za-z0-9_]*)/gm;
  const skip = new Set(['new', 'default', 'from', 'tests', 'main']);
  for (const f of rs.filter((g) => !isTest(g))) {
    const text = read(f);
    // Every inline test module, wherever it sits, is test code; the rest of
    // the file, also what follows such a module, is production.
    let head = '';
    let testText = '';
    let at = 0;
    for (const [start, end] of testModules(text)) {
      head += text.slice(at, start);
      testText += text.slice(start, end);
      at = end;
    }
    head += text.slice(at);
    const ownHead = tokenCounts(head, tok);
    const tail = tokenCounts(testText, tok);
    for (const name of new Set([...head.matchAll(item)].map((m) => m[1]))) {
      if (name.length < 3 || skip.has(name)) continue;
      const spellings = new Set([name, camel(name)]);
      let prod = 0;
      let test = tail.get(name) ?? 0;
      for (const [g, c] of counts) {
        if (g === f) continue;
        let k = 0;
        for (const s of spellings) k += c.get(s) ?? 0;
        if (k) isTest(g) ? (test += k) : (prod += k);
      }
      if (prod === 0 && (ownHead.get(name) ?? 0) <= 1) {
        add('rust-pub-items', { file: f, name, kind: test === 0 ? 'unused' : 'test-only', tests: test });
      }
    }
  }
}

// ── Tauri commands no desktop TS names; phone bridge functions JS never calls,
//    and calls of the host it never asks ─────────────────────────────────────
{
  const desktopTs = files
    .filter((f) => /^(desktop\/src|shared)\/.*\.tsx?$/.test(f) && !/\.test\./.test(f))
    .map(read)
    .join('\n');
  for (const f of files.filter((g) => g.startsWith('desktop/src-tauri/') && g.endsWith('.rs'))) {
    const command = /#\[tauri::command[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z_0-9]+)/g;
    for (const m of read(f).matchAll(command)) {
      if (!new RegExp(`['"\`]${m[1]}['"\`]`).test(desktopTs)) add('tauri-commands-never-invoked', { file: f, name: m[1] });
    }
  }
  const phoneJs = files
    .filter(
      (f) =>
        /^(mobile\/(src|index)|shared\/)/.test(f) &&
        /\.(ts|tsx)$/.test(f) &&
        !/\.test\./.test(f) &&
        !f.includes('/generated/'),
    )
    .map(read)
    .join('\n');
  // Either app may be the one that asks.
  const askers = files
    .filter((f) => /^desktop\/src\/.*\.tsx?$/.test(f) && !/\.test\./.test(f))
    .map(read)
    .concat(phoneJs)
    .join('\n');
  const hostCalls = 'shared/generated/HostCalls.ts';
  if (!files.includes(hostCalls)) skip('host-calls-never-asked', hostCalls);
  else {
    for (const [, name] of read(hostCalls).matchAll(/\b([a-z_0-9]+): CallShape</g)) {
      if (!new RegExp(`['"\`]${name}['"\`]`).test(askers)) add('host-calls-never-asked', { file: hostCalls, name });
    }
  }
  const moduleTs = 'mobile/modules/cal-ffi/src/CalFfiModule.ts';
  if (!files.includes(moduleTs)) skip('phone-bridge-never-called', moduleTs);
  else {
    const declared = [...read(moduleTs).matchAll(/^ {2}([a-zA-Z][A-Za-z0-9]*)\s*[(<]/gm)].map((m) => m[1]);
    for (const name of new Set(declared)) {
      if (!new RegExp(`\\b${name}\\b`).test(phoneJs)) add('phone-bridge-never-called', { file: moduleTs, name });
    }
  }
}

// ── Locale keys no code names, literally or by a dynamic prefix ──────────────
{
  // The core's, and what each app alone says.
  const german = ['locales/de/translation.json', 'desktop/locales/de.json', 'mobile/locales/de.json'];
  const flat = (obj, prefix = '') =>
    Object.entries(obj).flatMap(([k, v]) => {
      const key = prefix ? `${prefix}.${k}` : k;
      return v && typeof v === 'object' ? flat(v, key) : [key];
    });
  const text = files
    .filter((f) => /^(desktop|shared|mobile)\/.*\.(ts|tsx)$/.test(f) || /^(crates|adapters|desktop|mobile)\/.*\.rs$/.test(f) || f.endsWith('plugin.json'))
    .map(read)
    .join('\n');
  const strings = new Set([...text.matchAll(/['"`]([A-Za-z0-9_.\-${}]+)['"`]/g)].map((m) => m[1]));
  const dynamic = [...strings].filter((s) => s.includes('${'));
  for (const de of german) {
    if (!files.includes(de)) {
      skip('locale-keys', de);
      continue;
    }
    for (const key of flat(JSON.parse(read(de)))) {
      const base = key.replace(/_(zero|one|two|few|many|other)$/, '');
      const last = base.split('.').pop();
      const prefix = base.slice(0, base.lastIndexOf('.'));
      if (strings.has(key) || strings.has(base) || strings.has(last)) continue;
      if (dynamic.some((s) => s.startsWith(`${prefix}.`))) continue;
      add('locale-keys', { file: de, name: key });
    }
  }
}

// ── Markers worth a look: allow(dead_code), skipped tests, suppressions ──────
{
  const patterns = {
    'allow-dead-code': /#\[allow\([^)]*\b(dead_code|unused)/,
    'skipped-tests': /#\[ignore|\b(?:it|test|describe)\.(?:skip|todo)\(|\bxit\(|\bxdescribe\(/,
    'ts-suppressions': /@ts-ignore|@ts-expect-error/,
  };
  for (const f of files.filter((g) => /\.(ts|tsx|rs|kt|swift|js|mjs|cjs)$/.test(g))) {
    // Keyed by the line's text and the next line it decorates, not by its
    // line number, so a kept marker stays kept when lines above it move.
    // Only lines equal in both get a counter.
    const seen = new Map();
    const lines = read(f).split('\n');
    lines.forEach((raw, i) => {
      for (const [search, re] of Object.entries(patterns)) {
        if (!re.test(raw)) continue;
        const after = lines.slice(i + 1).find((l) => l.trim()) ?? '';
        const text = `${raw.trim().slice(0, 120)} >> ${after.trim().slice(0, 80)}`;
        const nth = (seen.get(`${search}|${text}`) ?? 0) + 1;
        seen.set(`${search}|${text}`, nth);
        add(search, { file: f, name: nth > 1 ? `${text} #${nth}` : text, line: i + 1 });
      }
    });
  }
}

// ── Dependencies nothing names ───────────────────────────────────────────────
{
  for (const pj of ['package.json', 'desktop/package.json', 'mobile/package.json', 'web/package.json']) {
    if (!files.includes(pj)) continue;
    const base = dirname(pj) === '.' ? '' : dirname(pj);
    const scope = files.filter(
      (f) =>
        (base ? f.startsWith(`${base}/`) : !/^(desktop|mobile|web)\//.test(f)) &&
        /\.(ts|tsx|js|mjs|cjs|json|astro|mdx|css)$/.test(f) &&
        !f.endsWith('package-lock.json') &&
        f !== pj,
    );
    const text = scope.map(read).join('\n');
    const json = JSON.parse(read(pj));
    for (const section of ['dependencies', 'devDependencies']) {
      for (const dep of Object.keys(json[section] ?? {})) {
        if (!text.includes(dep)) add('npm-deps', { file: pj, name: `${section}:${dep}` });
      }
    }
  }
  const manifests = files.filter((f) => f === 'Cargo.toml' || f.endsWith('/Cargo.toml'));
  // Each app is a workspace of its own, inside the core's folder.
  const roots = manifests.filter((f) => read(f).includes('[workspace.dependencies]'));
  const inside = (f, root) => f.startsWith(root.slice(0, -'Cargo.toml'.length));
  const rootOf = (f) => roots.filter((r) => inside(f, r)).sort((a, b) => b.length - a.length)[0];
  for (const toml of manifests) {
    const root = roots.includes(toml);
    const members = manifests.filter((f) => f !== toml && rootOf(f) === toml);
    const base = dirname(toml);
    // A root's [workspace.dependencies] is used when a member manifest names
    // the dependency; a crate's own dependency when its Rust code does.
    const haystack = root
      ? members.map(read).join('\n')
      : files
          .filter((f) => f.startsWith(`${base}/`) && f.endsWith('.rs'))
          .map(read)
          .join('\n');
    const deps = root ? /^workspace\.dependencies$/ : /^(?:target\..+\.)?(?:dev-|build-)?dependencies$/;
    const check = (sec, dep) => {
      const name = root ? dep : dep.replace(/-/g, '_');
      const used = root
        ? new RegExp(`^\\s*${name}(\\.workspace|\\s*=\\s*\\{[^}]*workspace)`, 'm').test(haystack)
        : new RegExp(`\\b${name}\\b`).test(haystack);
      if (!used) add('cargo-deps', { file: toml, name: `${sec}:${dep}` });
    };
    let section = '';
    for (const line of read(toml).split('\n')) {
      const header = line.match(/^\[(.+)\]\s*$/);
      if (header) {
        section = header[1];
        const dotted = section.match(/^(.*dependencies)\.([A-Za-z0-9_-]+)$/);
        if (dotted && deps.test(dotted[1])) check(dotted[1], dotted[2]);
        continue;
      }
      if (!deps.test(section)) continue;
      // `name = …` and the workspace form `name.workspace = true`.
      const dep = line.match(/^([A-Za-z0-9_-]+)(?:\.[A-Za-z_]+)?\s*=/);
      if (dep) check(section, dep[1]);
    }
  }
}

mkdirSync(OUT, { recursive: true });
const summary = {};
for (const search of SEARCHES) {
  const items = results[search];
  writeFileSync(join(OUT, `${search}.json`), `${JSON.stringify(items, null, 1)}\n`);
  summary[search] = skipped[search] ? `skipped: ${skipped[search]} is missing` : items.length;
}
writeFileSync(join(OUT, 'summary.json'), `${JSON.stringify(summary, null, 1)}\n`);
console.log(`Candidates${kept.size ? ` (after ${kept.size} kept keys)` : ''}, written to ${OUT}:`);
for (const [search, n] of Object.entries(summary)) console.log(`  ${search}: ${n}`);
