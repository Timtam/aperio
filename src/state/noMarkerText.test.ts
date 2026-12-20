import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';

/**
 * No surface spells a core error's facts as text (stage 2-3d of
 * DESIGN-write-operations.md). A core error crosses the hosts as its object,
 * and `writeErrorOf` (shared/eventWriteError.ts) is the one reader of it; the
 * words a refusal, a leftover or a read refusal is named by on the wire once
 * started the text both surfaces parsed (`provider-busy: http-429`). A string
 * literal, a template part or a JSX text that holds one of them followed by a
 * colon or a space where a host's words start — at its start, behind Expo's
 * `→ Caused by: `, or behind a code (`forbidden: `) — is that text again: a
 * reader that parses it, or a test that feeds it one, which no host sends any
 * more. Comments may still quote it, and a literal may name a token alone (a
 * `Record` key, a comparison with a fact).
 */

const ROOT = join(__dirname, '..', '..');

/** The words of a generated union of string literals. */
function wordsOf(generated: string): string[] {
  const text = readFileSync(join(ROOT, 'shared', 'generated', `${generated}.ts`), 'utf8');
  const union = text.slice(text.indexOf('export type'));
  return [...union.matchAll(/"([a-z0-9-]+)"/g)].map((match) => match[1]);
}

const TOKENS = [...wordsOf('WriteRefusal'), ...wordsOf('WriteLeftover'), ...wordsOf('ReadRefusal')];

/**
 * The literals that spell such words on purpose: a host's own words that
 * only look like a marker, which a test hands over to show they stay words.
 * Each is `file: literal`, the file relative to the repository; each must
 * still be there, so none outlives its test.
 */
const LOOKALIKES = new Set([
  'src/state/eventWriteError.test.ts: "server-refused: x"',
  'src/state/assigneePool.test.ts: "token-refused: x"',
]);

/** The TypeScript sources under `dir`, tests included. */
function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    if (name === 'node_modules' || name === 'generated') return [];
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return sources(path);
    return /\.tsx?$/.test(name) && !name.endsWith('.d.ts') ? [path] : [];
  });
}

/**
 * The text of every string literal, template part and JSX text in `text`,
 * read from its syntax tree, which knows a template's braces, a regular
 * expression's quotes and JSX as a scanner alone does not.
 */
export function literals(fileName: string, text: string): string[] {
  const kind = fileName.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const file = ts.createSourceFile(fileName, text, ts.ScriptTarget.Latest, false, kind);
  const found: string[] = [];
  const visit = (node: ts.Node): void => {
    if (
      ts.isStringLiteral(node) ||
      ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateHead(node) ||
      ts.isTemplateMiddle(node) ||
      ts.isTemplateTail(node)
    ) {
      found.push(node.text);
    } else if (ts.isJsxText(node)) {
      found.push(node.text.trim());
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
}

/** What Expo puts before the message a native module threw. */
const EXPO_CAUSE = '\u2192 Caused by: ';

/** A code in front of a host's words, as a desktop rejection was once said:
 *  spelled out (`forbidden: `), or substituted, which leaves a template part
 *  that starts with its colon (`${code}: `). */
const CODE_IN_FRONT = /^(?:[a-z_]+)?: /;

/**
 * Whether a literal holds a token followed by a colon or a space where a
 * host's words start: at its start, behind Expo's words, or behind a code,
 * leading space aside.
 */
export function holdsMarker(literal: string, tokens: readonly string[]): boolean {
  const cause = literal.lastIndexOf(EXPO_CAUSE);
  const starts = [literal, cause === -1 ? null : literal.slice(cause + EXPO_CAUSE.length)]
    .filter((start): start is string => start != null)
    .map((start) => start.trimStart())
    .flatMap((start) => {
      const code = CODE_IN_FRONT.exec(start);
      return code ? [start, start.slice(code[0].length).trimStart()] : [start];
    });
  return starts.some((start) =>
    tokens.some((token) => {
      if (!start.startsWith(token)) return false;
      const next = start.charAt(token.length);
      return next === ':' || next === ' ';
    }),
  );
}

describe('no marker text', () => {
  it('knows the words, and where a host would have put them', () => {
    expect(TOKENS).toContain('provider-busy');
    expect(TOKENS).toContain('partly-saved');
    expect(TOKENS).toContain('token-refused');
    expect(holdsMarker('partly-saved: x', TOKENS)).toBe(true);
    expect(holdsMarker('provider-busy http-429', TOKENS)).toBe(true);
    expect(holdsMarker('provider-busy', TOKENS)).toBe(false);
    expect(holdsMarker('forbidden: provider-busy: http-429', TOKENS)).toBe(true);
    expect(holdsMarker("has failed\n\u2192 Caused by: partly-saved: status", TOKENS)).toBe(true);
    expect(holdsMarker("has failed\n\u2192 Caused by: network: partly-saved x", TOKENS)).toBe(true);
    expect(holdsMarker(': provider-busy: http-429', TOKENS)).toBe(true);
    expect(holdsMarker('  partly-saved: x', TOKENS)).toBe(true);
    // Words that only quote one, as a refresh log's do, are words.
    expect(holdsMarker('access denied: provider-busy: http-429', TOKENS)).toBe(false);
  });

  it('reads every literal, in JSX and behind a regular expression too', () => {
    const snippet = [
      "const a = <div><Foo onChange={() => f()} />{'partly-saved: a'}</div>;",
      "const b = <p>Don't</p>; const c = 'provider-busy: c';",
      'const d = /"/.test(x) ? `token-refused: ${d}` : "";',
      "const e = new Error(`Calling the 'x' function has failed\\n\\u2192 Caused by: created-may-stand: e`);",
      "const f = { code: 'network', message: 'forbidden: server-refused: f' };",
      'const g = <p>uid-taken: g</p>;',
      'const h = { message: `${code}: provider-busy: h` };',
      "const i = ' section-full: i';",
    ].join('\n');
    const found = literals('snippet.tsx', snippet).filter((literal) => holdsMarker(literal, TOKENS));
    expect(found).toEqual([
      'partly-saved: a',
      'provider-busy: c',
      'token-refused: ',
      "Calling the 'x' function has failed\n\u2192 Caused by: created-may-stand: e",
      'forbidden: server-refused: f',
      'uid-taken: g',
      ': provider-busy: h',
      ' section-full: i',
    ]);
  });

  it('finds none in shared/, src/ or mobile/src but the lookalikes it names', () => {
    // This file's own literals show the rule.
    const files = ['shared', 'src', join('mobile', 'src')]
      .flatMap((dir) => sources(join(ROOT, dir)))
      .filter((path) => path !== __filename);
    expect(files.length).toBeGreaterThan(500);
    const found = files.flatMap((path) =>
      literals(path, readFileSync(path, 'utf8'))
        .filter((literal) => holdsMarker(literal, TOKENS))
        .map((literal) => `${relative(ROOT, path).replaceAll('\\', '/')}: ${JSON.stringify(literal)}`),
    );
    expect(found.filter((one) => !LOOKALIKES.has(one))).toEqual([]);
    expect([...LOOKALIKES].filter((one) => !found.includes(one))).toEqual([]);
  });
});
