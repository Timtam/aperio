// The text a core error once was on the wire, which no app may read or write any more
// (stage 2-3d of DESIGN-write-operations.md). A core error crosses the hosts as its object,
// and `writeErrorOf` (`eventWriteError.ts`) is the one reader of it; the words a refusal, a
// leftover or a read refusal is named by on the wire once started the text both apps parsed
// (`provider-busy: http-429`). A string literal, a template part or a JSX text that holds one
// of them followed by a colon or a space where a host's words start — at its start, behind
// Expo's `→ Caused by: `, or behind a code (`forbidden: `) — is that text again: a reader
// that parses it, or a test that feeds it one, which no host sends any more. Comments may
// still quote it, and a literal may name a token alone (a `Record` key, a comparison with a
// fact).

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import ts from 'typescript';

import { sourcesIn } from './sources';

/** The words of a generated union of string literals. */
function wordsOf(shared: string, generated: string): string[] {
  const text = readFileSync(join(shared, 'generated', `${generated}.ts`), 'utf8');
  const union = text.slice(text.indexOf('export type'));
  return [...union.matchAll(/"([a-z0-9-]+)"/g)].map((match) => match[1]);
}

/** The words a core error is named by, as `shared` has them. */
export const markersOf = (shared: string): string[] =>
  ['WriteRefusal', 'WriteLeftover', 'ReadRefusal'].flatMap((name) => wordsOf(shared, name));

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

/** Every such text in the sources under `folder`, as `file: "literal"`. */
export function markerTextIn(folder: string, tokens: readonly string[]): string[] {
  const sources = sourcesIn(folder);
  // Nothing was read where a folder is named wrongly.
  if (sources.length < 50) throw new Error(`only ${sources.length} sources in ${folder}`);
  return sources.flatMap(({ file, text }) =>
    literals(file, text)
      .filter((literal) => holdsMarker(literal, tokens))
      .map((literal) => `${file}: ${JSON.stringify(literal)}`),
  );
}
