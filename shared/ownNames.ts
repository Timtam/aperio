/** What you create while its provider cannot take it goes by a name Aperio gave it
 *  until it stands there, and then by the provider's. For some weeks the row says
 *  which name it had (`was`), so a surface keeps knowing it: the same row stays
 *  where the focus is, and what was opened before finds it still
 *  (`DESIGN-write-operations.md` §9.5). */

type Named = { id: string; was?: string | null };

/** Whether `item` is still to be created: nothing is kept by its name beside it. */
export const isToBeCreated = (item: Named): boolean => item.was != null && item.was === item.id;

/** What tells a row from the others, the same before and after its provider named
 *  it. */
export const lastingKey = (item: Named): string => item.was ?? item.id;

/** Whether `item` is the one that goes, or went, by `id`. */
export const goesBy = (item: Named, id: string): boolean => item.id === id || item.was === id;

/** The id by which what was opened as `id` goes now, as `rows` have it. */
export const idNow = (id: string, rows: readonly Named[]): string =>
  rows.find((row) => row.was === id)?.id ?? id;

/** What was noted of `ids`, by the ids they go by now; `ids` itself where that is the
 *  same. */
export function idsNow(ids: Set<string>, rows: readonly Named[]): Set<string> {
  const named = rows.filter((row) => row.was != null && row.was !== row.id && ids.has(row.was));
  if (named.length === 0) return ids;
  const now = new Set(ids);
  for (const { id, was } of named) {
    now.delete(was as string);
    now.add(id);
  }
  return now;
}
