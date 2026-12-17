#!/usr/bin/env node
// Scout for code that may no longer be needed. Read-only, no dependencies.
//
//   node scripts/scout-unused.mjs [--out <dir>] [--keep <file>]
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
// purpose, so the next round sees only what is new.

import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const option = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const OUT = option('--out') ?? join(ROOT, 'target', 'scout-unused');
const KEEP = option('--keep');
if (KEEP && !existsSync(KEEP)) {
  console.error(`--keep: ${KEEP} does not exist`);
  process.exit(2);
}
const kept = new Set(KEEP ? JSON.parse(readFileSync(KEEP, 'utf8')) : []);

const files = execFileSync('git', ['-C', ROOT, 'ls-files'], { encoding: 'utf8' })
  .split('\n')
  .filter(Boolean);
const cache = new Map();
const read = (f) => {
  if (!cache.has(f)) {
    try {
      cache.set(f, readFileSync(join(ROOT, f), 'utf8'));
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
  'locale-keys',
  'allow-dead-code',
  'skipped-tests',
  'ts-suppressions',
  'npm-deps',
  'cargo-deps',
];
const results = Object.fromEntries(SEARCHES.map((search) => [search, []]));
const add = (search, item) => {
  item.key = `${search}|${item.file ?? ''}|${item.name ?? ''}`;
  if (!kept.has(item.key)) results[search].push(item);
};

// ── TS exports nobody else names; files no production code imports ──────────
{
  const isTest = (f) => /(\.test\.|\.spec\.|\/test-stubs\/|test-setup|\/__tests__\/|\/tests?\/|contractSupport)/.test(f);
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
{
  const tok = /[A-Za-z_][A-Za-z0-9_]*/g;
  const rs = files.filter((f) => f.endsWith('.rs'));
  // A test module kept in its own file (`#[cfg(test)] mod tests;`) is test
  // code wherever it lives, whatever it is called.
  const testFiles = new Set();
  for (const f of rs) {
    const own = /\/(mod|lib|main)\.rs$/.test(f) ? dirname(f) : f.slice(0, -3);
    for (const m of read(f).matchAll(/#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g)) {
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
    // Only an inline test module ends the production part; a lone
    // `#[cfg(test)]` helper or `mod tests;` higher up does not.
    const inline = [...text.matchAll(/#\[cfg\(test\)\]\s*mod\s+\w+\s*\{/g)].pop();
    const cut = inline ? inline.index : -1;
    const head = cut < 0 ? text : text.slice(0, cut);
    const ownHead = tokenCounts(head, tok);
    const tail = cut < 0 ? new Map() : tokenCounts(text.slice(cut), tok);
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

// ── Tauri commands no desktop TS names; phone bridge functions JS never calls ─
{
  const desktopTs = files
    .filter((f) => /^(src|shared)\/.*\.tsx?$/.test(f) && !/\.test\./.test(f))
    .map(read)
    .join('\n');
  for (const f of files.filter((g) => g.startsWith('src-tauri/') && g.endsWith('.rs'))) {
    const command = /#\[tauri::command[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z_0-9]+)/g;
    for (const m of read(f).matchAll(command)) {
      if (!new RegExp(`['"\`]${m[1]}['"\`]`).test(desktopTs)) add('tauri-commands-never-invoked', { file: f, name: m[1] });
    }
  }
  const moduleTs = 'mobile/modules/cal-ffi/src/CalFfiModule.ts';
  if (files.includes(moduleTs)) {
    const phoneJs = files
      .filter((f) => /^(mobile\/(src|index)|shared\/)/.test(f) && /\.(ts|tsx)$/.test(f) && !/\.test\./.test(f))
      .map(read)
      .join('\n');
    const declared = [...read(moduleTs).matchAll(/^ {2}([a-zA-Z][A-Za-z0-9]*)\s*[(<]/gm)].map((m) => m[1]);
    for (const name of new Set(declared)) {
      if (!new RegExp(`\\b${name}\\b`).test(phoneJs)) add('phone-bridge-never-called', { file: moduleTs, name });
    }
  }
}

// ── Locale keys no code names, literally or by a dynamic prefix ──────────────
{
  const de = 'locales/de/translation.json';
  if (files.includes(de)) {
    const flat = (obj, prefix = '') =>
      Object.entries(obj).flatMap(([k, v]) => {
        const key = prefix ? `${prefix}.${k}` : k;
        return v && typeof v === 'object' ? flat(v, key) : [key];
      });
    const text = files
      .filter((f) => /^(src|shared|mobile)\/.*\.(ts|tsx)$/.test(f) || /^crates\/.*\.rs$/.test(f) || f.endsWith('plugin.json'))
      .map(read)
      .join('\n');
    const strings = new Set([...text.matchAll(/['"`]([A-Za-z0-9_.\-${}]+)['"`]/g)].map((m) => m[1]));
    const dynamic = [...strings].filter((s) => s.includes('${'));
    for (const key of flat(JSON.parse(read(de)))) {
      const base = key.replace(/_(zero|one|two|few|many|other)$/, '');
      const last = base.split('.').pop();
      const prefix = base.slice(0, base.lastIndexOf('.'));
      if (strings.has(base) || strings.has(last)) continue;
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
  const self = 'scripts/scout-unused.mjs'; // its own patterns are not hits
  for (const f of files.filter((g) => g !== self && /\.(ts|tsx|rs|kt|swift|js|mjs|cjs)$/.test(g))) {
    // Keyed by the line's text (and which of its equal twins it is), so a
    // kept marker stays kept when lines above it move.
    const seen = new Map();
    read(f)
      .split('\n')
      .forEach((raw, i) => {
        for (const [search, re] of Object.entries(patterns)) {
          if (!re.test(raw)) continue;
          const text = raw.trim().slice(0, 160);
          const nth = (seen.get(`${search}|${text}`) ?? 0) + 1;
          seen.set(`${search}|${text}`, nth);
          add(search, { file: f, name: nth > 1 ? `${text} #${nth}` : text, line: i + 1 });
        }
      });
  }
}

// ── Dependencies nothing names ───────────────────────────────────────────────
{
  for (const pj of ['package.json', 'mobile/package.json', 'web/package.json']) {
    if (!files.includes(pj)) continue;
    const base = dirname(pj) === '.' ? '' : dirname(pj);
    const scope = files.filter(
      (f) =>
        (base ? f.startsWith(`${base}/`) : !/^(mobile|web)\//.test(f)) &&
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
  const members = manifests.filter((f) => f !== 'Cargo.toml');
  for (const toml of manifests) {
    const root = toml === 'Cargo.toml';
    const base = dirname(toml);
    // The root's [workspace.dependencies] is used when a member manifest names
    // the dependency; a crate's own dependency when its Rust code does.
    const haystack = root
      ? members.map(read).join('\n')
      : files
          .filter((f) => f.startsWith(`${base}/`) && f.endsWith('.rs'))
          .map(read)
          .join('\n');
    const deps = root ? /^workspace\.dependencies$/ : /^(?:target\..+\.)?(?:dev-|build-)?dependencies$/;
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
    function check(sec, dep) {
      const name = root ? dep : dep.replace(/-/g, '_');
      const used = root
        ? new RegExp(`^\\s*${name}(\\.workspace|\\s*=\\s*\\{[^}]*workspace)`, 'm').test(haystack)
        : new RegExp(`\\b${name}\\b`).test(haystack);
      if (!used) add('cargo-deps', { file: toml, name: `${sec}:${dep}` });
    }
  }
}

mkdirSync(OUT, { recursive: true });
const summary = {};
for (const search of SEARCHES) {
  const items = results[search];
  writeFileSync(join(OUT, `${search}.json`), `${JSON.stringify(items, null, 1)}\n`);
  summary[search] = items.length;
}
writeFileSync(join(OUT, 'summary.json'), `${JSON.stringify(summary, null, 1)}\n`);
console.log(`Candidates${kept.size ? ` (after ${kept.size} kept keys)` : ''}, written to ${OUT}:`);
for (const [search, n] of Object.entries(summary)) console.log(`  ${search}: ${n}`);
