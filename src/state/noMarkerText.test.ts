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
 * literal that starts with one of them followed by a colon or a space is that
 * text again: a reader that parses it, or a test that feeds it one, which no
 * host sends any more. Comments may still quote it, and a literal may name a
 * token alone (a `Record` key, a comparison with a fact).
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
 * Each is `file: literal`, the file relative to the repository.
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

/** The keywords after which a `/` starts a regular expression, not a division. */
const STARTS_AN_EXPRESSION = new Set([
  ts.SyntaxKind.ReturnKeyword,
  ts.SyntaxKind.TypeOfKeyword,
  ts.SyntaxKind.InstanceOfKeyword,
  ts.SyntaxKind.InKeyword,
  ts.SyntaxKind.OfKeyword,
  ts.SyntaxKind.NewKeyword,
  ts.SyntaxKind.DeleteKeyword,
  ts.SyntaxKind.VoidKeyword,
  ts.SyntaxKind.ThrowKeyword,
  ts.SyntaxKind.CaseKeyword,
  ts.SyntaxKind.DoKeyword,
  ts.SyntaxKind.ElseKeyword,
  ts.SyntaxKind.YieldKeyword,
  ts.SyntaxKind.AwaitKeyword,
]);

/** The tokens after which a `/` divides: the end of an operand. */
const ENDS_AN_OPERAND = new Set([
  ts.SyntaxKind.Identifier,
  ts.SyntaxKind.PrivateIdentifier,
  ts.SyntaxKind.CloseParenToken,
  ts.SyntaxKind.CloseBracketToken,
  ts.SyntaxKind.NumericLiteral,
  ts.SyntaxKind.BigIntLiteral,
  ts.SyntaxKind.StringLiteral,
  ts.SyntaxKind.NoSubstitutionTemplateLiteral,
  ts.SyntaxKind.TemplateTail,
  ts.SyntaxKind.RegularExpressionLiteral,
  ts.SyntaxKind.PlusPlusToken,
  ts.SyntaxKind.MinusMinusToken,
  ts.SyntaxKind.ExclamationToken,
]);

function dividesAfter(kind: ts.SyntaxKind): boolean {
  if (ENDS_AN_OPERAND.has(kind)) return true;
  const keyword = kind >= ts.SyntaxKind.FirstKeyword && kind <= ts.SyntaxKind.LastKeyword;
  return keyword && !STARTS_AN_EXPRESSION.has(kind);
}

/**
 * The text of every string literal and template part in a source file. The
 * scanner alone reads tokens without the parser's context, so this tracks it
 * as far as literals need: which `}` resumes a template, and which `/` starts
 * a regular expression, whose quotes are no string.
 */
function literals(path: string): string[] {
  const text = readFileSync(path, 'utf8');
  const variant = path.endsWith('x') ? ts.LanguageVariant.JSX : ts.LanguageVariant.Standard;
  const scanner = ts.createScanner(ts.ScriptTarget.Latest, true, variant, text);
  const found: string[] = [];
  // What each open brace closes: a block or an object, or a template's `${`.
  const braces: ('brace' | 'template')[] = [];
  let previous = ts.SyntaxKind.Unknown;
  for (let kind = scanner.scan(); kind !== ts.SyntaxKind.EndOfFileToken; kind = scanner.scan()) {
    if (kind === ts.SyntaxKind.OpenBraceToken) braces.push('brace');
    if (kind === ts.SyntaxKind.CloseBraceToken && braces.pop() === 'template') {
      kind = scanner.reScanTemplateToken(false);
    }
    if (
      (kind === ts.SyntaxKind.SlashToken || kind === ts.SyntaxKind.SlashEqualsToken) &&
      !dividesAfter(previous)
    ) {
      kind = scanner.reScanSlashToken();
    }
    switch (kind) {
      case ts.SyntaxKind.TemplateHead:
      case ts.SyntaxKind.TemplateMiddle:
        braces.push('template');
        found.push(scanner.getTokenValue());
        break;
      case ts.SyntaxKind.StringLiteral:
      case ts.SyntaxKind.NoSubstitutionTemplateLiteral:
      case ts.SyntaxKind.TemplateTail:
        found.push(scanner.getTokenValue());
        break;
    }
    previous = kind;
  }
  return found;
}

/** Whether a literal starts with a token followed by a colon or a space. */
export function startsWithMarker(literal: string, tokens: readonly string[]): boolean {
  return tokens.some((token) => {
    if (!literal.startsWith(token)) return false;
    const next = literal.charAt(token.length);
    return next === ':' || next === ' ';
  });
}

describe('no marker text', () => {
  it('knows the words', () => {
    expect(TOKENS).toContain('provider-busy');
    expect(TOKENS).toContain('partly-saved');
    expect(TOKENS).toContain('token-refused');
    expect(startsWithMarker('partly-saved: x', TOKENS)).toBe(true);
    expect(startsWithMarker('provider-busy http-429', TOKENS)).toBe(true);
    expect(startsWithMarker('provider-busy', TOKENS)).toBe(false);
    expect(startsWithMarker('access denied: provider-busy: http-429', TOKENS)).toBe(false);
  });

  it('finds none in a string literal of shared/, src/ or mobile/src', () => {
    // This file's own literals show the rule.
    const files = ['shared', 'src', join('mobile', 'src')]
      .flatMap((dir) => sources(join(ROOT, dir)))
      .filter((path) => path !== __filename);
    expect(files.length).toBeGreaterThan(500);
    const found = files.flatMap((path) =>
      literals(path)
        .filter((literal) => startsWithMarker(literal, TOKENS))
        .map((literal) => `${relative(ROOT, path).replaceAll('\\', '/')}: ${JSON.stringify(literal)}`)
        .filter((found) => !LOOKALIKES.has(found)),
    );
    expect(found).toEqual([]);
  });
});
