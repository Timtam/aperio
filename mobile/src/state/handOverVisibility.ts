import AsyncStorage from '@react-native-async-storage/async-storage';
import { show, type SourceKind } from '@aperio/shared';

import { logLine } from '../api/logs';

/** What was chosen before the host kept it (TODO.md names when this can go). */
const HIDDEN: [string, SourceKind][] = [
  ['aperio.calendars.hidden.v1', 'calendars'],
  ['aperio.contacts.hiddenBooks.v1', 'contacts'],
];
const TASK_LISTS = 'aperio.selection.v1';

/** Hand it over, once. Where that fails it is tried again with the next start. */
export async function handOverVisibility(): Promise<void> {
  try {
    for (const [key, kind] of HIDDEN) {
      const text = await AsyncStorage.getItem(key);
      if (text === null) continue;
      const hidden = JSON.parse(text) as string[];
      if (hidden.length > 0) await show(kind, hidden, false);
      await AsyncStorage.removeItem(key);
    }
    const text = await AsyncStorage.getItem(TASK_LISTS);
    if (text === null) return;
    const old = JSON.parse(text) as { taskLists?: string[]; knownTaskListIds?: string[] };
    const hidden = (old.knownTaskListIds ?? []).filter((id) => !old.taskLists?.includes(id));
    if (hidden.length > 0) await show('tasks', hidden, false);
    await AsyncStorage.removeItem(TASK_LISTS);
  } catch (err) {
    void logLine('warn', `what was hidden before could not be handed over: ${String(err)}`);
  }
}
