import ts from 'typescript';

import de from '@aperio/locales/de/translation.json';
import en from '@aperio/locales/en/translation.json';

import { shippedIn } from './sources';

/**
 * The texts, for the tests that hold them to each other and to the code. Those the core
 * says, or more than one app, are in `locales/`; an app keeps what it alone says in its own
 * `locales/` (`<language>.json`), which i18next looks in after them (`fallbackNS`).
 */

export type Texts = { [key: string]: string | Texts };

/** Each text by its whole key. */
export function flat(texts: Texts, prefix = ''): Map<string, string> {
  return new Map(
    Object.entries(texts).flatMap(([name, text]): [string, string][] => {
      const key = prefix + name;
      return typeof text === 'string' ? [[key, text]] : [...flat(text, `${key}.`)];
    }),
  );
}

const missingIn = (texts: Texts, those: Texts) => {
  const there = flat(texts);
  return [...flat(those).keys()].filter((key) => !there.has(key));
};

/** The keys one language has and the other lacks: said in English without a word of it. */
export const inOneLanguage = (german: Texts, english: Texts): string[] => [
  ...missingIn(english, german),
  ...missingIn(german, english),
];

/** Those of an app that are among the texts for everybody too, which would hide them. */
export const saidTwice = (own: Texts): string[] => {
  const ofAll = flat(de);
  return [...flat(own).keys()].filter((key) => ofAll.has(key));
};

/** Those that name an adapter: its manifest does, so that one Aperio does not bring along has
 *  a name as well. */
export const namesOfAdapters = (texts: Texts): string[] =>
  [...flat(texts).keys()].filter((key) =>
    /^(dialogs\.accounts\.kindName|syncAccountsConnect\.kind)\./.test(key),
  );

/** What stands for the parts of a template that are only known as it runs. */
const PART = '*';

/** A string of the code, and whether it is asked for as a text: `t('…')`, `i18n.t('…')`. */
interface Named {
  key: string;
  asked: boolean;
}

const asksForText = (node: ts.Node): node is ts.CallExpression =>
  ts.isCallExpression(node) &&
  (ts.isPropertyAccessExpression(node.expression)
    ? node.expression.name.text === 't'
    : ts.isIdentifier(node.expression) && node.expression.text === 't');

/** Every string of `text`, a template as one with {@link PART} for what is put in. */
function strings(fileName: string, text: string): Named[] {
  const kind = fileName.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const file = ts.createSourceFile(fileName, text, ts.ScriptTarget.Latest, false, kind);
  const found: Named[] = [];
  const visit = (node: ts.Node, asked: boolean): void => {
    if (ts.isStringLiteralLike(node)) found.push({ key: node.text, asked });
    if (ts.isTemplateExpression(node)) {
      const rest = node.templateSpans.map(({ literal }) => PART + literal.text);
      found.push({ key: node.head.text + rest.join(''), asked });
    }
    ts.forEachChild(node, (child) => {
      const either = ts.isConditionalExpression(node) && child !== node.condition;
      const goesOn = asked && (either || ts.isParenthesizedExpression(node));
      visit(child, goesOn || (asksForText(node) && child === node.arguments[0]));
    });
  };
  visit(file, false);
  return found;
}

const PLURAL = /_(zero|one|two|few|many|other)$/;

/** The keys the sources under `folder` name that no text has, neither one for everybody nor
 *  one of `own`: they would be said as they stand. */
export function unknownTexts(folder: string, own: Texts = {}): string[] {
  const keys = [...flat(de).keys(), ...flat(own).keys()];
  const groups = [...keys, ...keys.map((key) => key.replace(PLURAL, ''))].flatMap((key) => {
    const parts = key.split('.');
    return parts.map((_, at) => parts.slice(0, at + 1).join('.'));
  });
  const known = new Set(groups);
  const all = [...known].join('\n');
  const tops = new Set(keys.map((key) => key.split('.')[0]));
  const isKnown = (named: string) => {
    if (!named.includes(PART)) return known.has(named);
    const pattern = named.split(PART).map((part) => part.replace(/\./g, '\\.'));
    return new RegExp(`^${pattern.join('[\\w.]+')}$`, 'm').test(all);
  };
  const isKey = (named: string) =>
    /^[a-z]\w*(\.[\w*]+)+$/i.test(named) && tops.has(named.split('.')[0]);
  const unknown = shippedIn(folder).flatMap(({ file, text }) =>
    strings(file, text)
      .filter(({ key, asked }) => (asked || isKey(key)) && !isKnown(key))
      .map(({ key }) => `${file}: ${key}`),
  );
  return [...new Set(unknown)];
}

export { de, en };
