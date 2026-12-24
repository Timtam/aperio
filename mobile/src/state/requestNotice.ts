import { Alert } from 'react-native';
import AsyncStorage from '@react-native-async-storage/async-storage';

import i18n from '../../i18n';
import { logLine } from '../api/logs';
import { whenAlertCanShow } from './whenAlertCanShow';

// What the app has to say about a request made elsewhere, to Siri
// (`queuedActions.ts`): that it was not carried out, or not yet. Nobody stands
// in a dialog that could say so, and the app may be locked or in the background
// by then, so it is kept until an alert can show it.

const KEY = 'aperio.requestNotices';

interface Notices {
  /** Not shown yet, by the request they are about. */
  untold: { id: string; sentence: string }[];
  /** The requests that wait and of which that was said. */
  later: string[];
}

let last: Promise<unknown> = Promise.resolve();

async function read(): Promise<Notices> {
  const none = { untold: [], later: [] };
  try {
    const kept = JSON.parse((await AsyncStorage.getItem(KEY)) ?? 'null') as Notices | null;
    return { ...none, ...kept };
  } catch {
    return none;
  }
}

/** Change what is kept, one after the other. Gives back what was kept before. */
function change(to: (now: Notices) => Notices): Promise<Notices> {
  const turn = last.then(async () => {
    const now = await read();
    await AsyncStorage.setItem(KEY, JSON.stringify(to(now)));
    return now;
  });
  last = turn.catch(() => undefined);
  return turn;
}

const without = (now: Notices, id: string): Notices => ({
  untold: now.untold.filter((one) => one.id !== id),
  later: now.later.filter((one) => one !== id),
});

/** Say `sentence` of the request `id`, once an alert can show it. */
export async function tellOfRequest(id: string, sentence: string): Promise<void> {
  await change((now) => {
    const rest = without(now, id);
    return { ...rest, untold: [...rest.untold, { id, sentence }] };
  });
  void showRequestNotices();
}

/** [`tellOfRequest`] for a request that waits: once, however often it is tried. */
export async function tellRequestWaits(id: string, sentence: string): Promise<void> {
  await change((now) =>
    now.later.includes(id)
      ? now
      : { untold: [...now.untold, { id, sentence }], later: [...now.later, id] },
  );
  void showRequestNotices();
}

/** The request `id` was carried out: that it waits is not to be said any more. */
export async function forgetRequest(id: string): Promise<void> {
  await change((now) => without(now, id));
}

/** Show what was not said yet, in one alert. Also called at the start: the app may
 *  have ended before it could. Never throws. */
export async function showRequestNotices(): Promise<void> {
  try {
    if ((await read()).untold.length === 0) return;
    await whenAlertCanShow();
    const { untold } = await change((now) => ({ ...now, untold: [] }));
    if (untold.length === 0) return;
    Alert.alert(
      i18n.t('mobile.spoken.title'),
      untold.map((one) => one.sentence).join('\n\n'),
      [{ text: i18n.t('dialogs.close'), style: 'cancel' }],
      { cancelable: true },
    );
  } catch (err) {
    void logLine('warn', `spoken requests: ${err instanceof Error ? err.message : String(err)}`);
  }
}
