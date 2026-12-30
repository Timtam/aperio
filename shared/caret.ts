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
