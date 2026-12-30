import { show, type SourceKind } from '@aperio/shared';

/** What was chosen before the host kept it (TODO.md names when this can go). */
const KEY = 'aperio.selection.v1';

/** Hand it over, once. Where that fails it is tried again with the next start. */
export async function handOverVisibility(): Promise<void> {
  try {
    const text = localStorage.getItem(KEY);
    if (text === null) return;
    const old = JSON.parse(text) as Record<string, string[] | undefined>;
    const kinds: [SourceKind, string[], string[]][] = [
      ['calendars', old.calendars ?? [], old.knownCalendarIds ?? []],
      ['tasks', old.taskLists ?? [], old.knownTaskListIds ?? []],
      ['contacts', old.contactLists ?? [], old.knownContactListIds ?? []],
    ];
    for (const [kind, selected, known] of kinds) {
      const hidden = known.filter((id) => !selected.includes(id));
      if (hidden.length > 0) await show(kind, hidden, false);
      if (kind === 'contacts' && selected.length > 0) await show(kind, selected, true);
    }
    localStorage.removeItem(KEY);
  } catch (err) {
    console.error('what was hidden before could not be handed over', err);
  }
}
