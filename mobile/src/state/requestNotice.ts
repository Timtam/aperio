import { Alert } from 'react-native';
import AsyncStorage from '@react-native-async-storage/async-storage';

import { pendingReason, type PendingNews } from '@aperio/shared';

import i18n from '../../i18n';
import { whenNothingHeld } from '../a11y/speechHold';
import { logLine } from '../api/logs';
import { whenAlertCanShow } from './whenAlertCanShow';

// What the app has to say about a request made elsewhere, to Siri
// (`queuedActions.ts`), that could not be carried out. Nobody stands in a dialog
// that could say so, and the app may be locked or in the background by then, so it
// is kept until an alert can show it. One that waits for its provider is not said here:
// it is among the pending changes. So is one its provider turned away, and as long as the
// app stays open that is said here as well.

const KEY = 'aperio.requestNotices';

/** What was not shown yet, by the request it is about. */
type Notices = { id: string; sentence: string }[];

let last: Promise<unknown> = Promise.resolve();

async function read(): Promise<Notices> {
  try {
    const kept = JSON.parse((await AsyncStorage.getItem(KEY)) ?? '[]') as Notices;
    return Array.isArray(kept) ? kept : [];
  } catch {
    return [];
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

/** Keep `sentence` of the request `id` until an alert shows it. */
async function keep(id: string, sentence: string): Promise<void> {
  await change((now) => [...now.filter((one) => one.id !== id), { id, sentence }]);
}

/** Say `sentence` of the request `id`, once an alert can show it. */
export async function tellOfRequest(id: string, sentence: string): Promise<void> {
  await keep(id, sentence);
  void showRequestNotices();
}

/** What a request asks for. */
type Asked = 'event' | 'task';

/** What was asked for since the app was started and has not arrived, by the id it has
 *  until then. */
const underWay = new Map<string, Asked>();

/** `made` was asked for, and may not have arrived. */
export function noteRequest(asked: Asked, made: { id: string; pending?: unknown }): void {
  if (made.pending != null) underWay.set(made.id, asked);
}

/** Of `news`, keep for an alert which requests a provider turned away, and why
 *  (`showRequestNotices` shows it). Gives back what is still to be said. */
export async function keepRefusedRequests(news: PendingNews[]): Promise<PendingNews[]> {
  const rest: PendingNews[] = [];
  for (const change of news) {
    const asked = underWay.get(change.item);
    // One that asks you something may still be turned away.
    if (change.state !== 'question') underWay.delete(change.item);
    if (asked == null || change.state !== 'refused' || change.reason == null) {
      rest.push(change);
      continue;
    }
    const { title, reason } = change;
    // Not the new item is what the provider does not find.
    const sentence =
      reason.class === 'not_found'
        ? i18n.t('pendingChanges.news.refused.gone.create', { title })
        : i18n.t(`mobile.spoken.${asked}.failed`, { title, reason: pendingReason(reason, i18n.t) });
    try {
      await keep(change.item, `${sentence} ${i18n.t('pendingChanges.news.where')}`);
    } catch {
      rest.push(change);
    }
  }
  return rest;
}

/** Show what was not said yet, in one alert. Also called at the start: the app may
 *  have ended before it could. Never throws. */
export async function showRequestNotices(): Promise<void> {
  try {
    if ((await read()).length === 0) return;
    // It takes the screen reader along, and would cut off what is being said. While it
    // waited for the app something else may have begun.
    do await whenNothingHeld();
    while (await whenAlertCanShow());
    const untold = await change(() => []);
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
