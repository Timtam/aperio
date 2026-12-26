/**
 * What an open editor makes of a meeting written into its event beside it.
 *
 * "Create a meeting" and "Remove the meeting" are saves of their own: they put the
 * meeting's lines into the stored event, or take them out, while its editor stands open
 * with texts of the person's own. Only what that save changed comes into the fields.
 */

/** The texts of an event a meeting's link was put into, or taken out of. */
export interface LinkedTexts {
  location: string | null;
  description: string | null;
}

/**
 * `opened`, the copy an open editor's save is made from, where a meeting's link was
 * written into that very event since, by a save of its own: `linked` are its texts from
 * then on, which the editor's fields show too. Measured from the texts before it, the
 * link would pass for another device's change, and one the user takes out for a field
 * left alone.
 */
export function openedWithLink<E extends LinkedTexts>(opened: E, linked: LinkedTexts | null): E {
  if (!linked) return opened;
  return { ...opened, location: linked.location, description: linked.description };
}

/**
 * The place field once the link went from `before` to `after`: a place typed meanwhile
 * stays, for people sit there.
 */
export function placeWithLink(typed: string, before: string | null, after: string | null): string {
  return typed === (before ?? '') ? (after ?? '') : typed;
}

/**
 * The description field once the meeting's lines went from `before` to `after`. Of a text
 * typed meanwhile only those lines change: the ones that came stand under it, as they do
 * in the event, and the ones that went are taken out wherever they stand by now.
 */
export function textWithLink(typed: string, before: string | null, after: string | null): string {
  if (typed === (before ?? '')) return after ?? '';
  const had = linesOf(before ?? '');
  const has = linesOf(after ?? '');
  const came = without(has, had);
  const went = without(had, has);
  let text = typed;
  if (went.length > 0) {
    const left = without(typed.split(/\r?\n/), went).join('\n').replace(/\n{3,}/g, '\n\n');
    text = left.replace(/^\n+/, '').replace(/\n$/, '');
  }
  if (came.length === 0) return text;
  const lines = came.join('\n');
  if (text.trim() === '') return lines;
  // What was typed stays to the letter, a space at its end too: more is to follow it.
  const breaks = text.length - text.replace(/\n+$/, '').length;
  return `${text}${'\n'.repeat(Math.max(0, 2 - breaks))}${lines}`;
}

/**
 * Where the cursor at `caret` of `before` stands once the field reads `after`: at the
 * same letter. Set anew, a field puts it to the end, and what is typed next would run
 * into the lines that came.
 */
export function caretAfter(before: string, after: string, caret: number): number {
  if (after.startsWith(before.slice(0, caret))) return caret;
  const rest = before.slice(caret);
  return after.endsWith(rest) ? after.length - rest.length : Math.min(caret, after.length);
}

function linesOf(text: string): string[] {
  const lines = text.split(/\r?\n/).map((line) => line.trimEnd());
  return lines.filter((line) => line !== '');
}

/** `lines` less each line of `gone`, once. */
function without(lines: string[], gone: string[]): string[] {
  const left = [...gone];
  return lines.filter((line) => {
    const at = left.indexOf(line.trimEnd());
    if (at < 0) return true;
    left.splice(at, 1);
    return false;
  });
}
