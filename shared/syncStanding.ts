// How the sync stands, as the host tells it (`host_core::sync_standing`): one copy for
// everybody who shows it.

import { coreRule } from './core';
import { failureOf } from './eventWriteError';
import type { SyncNews } from './generated/SyncNews';
import type { SyncQuestion } from './generated/SyncQuestion';
import type { SyncStanding } from './generated/SyncStanding';
import type { SyncTone } from './generated/SyncTone';
import { hostCall } from './hostCall';
import { onHostEvent } from './hostEvents';
import { say } from './say';

export type { SyncNews, SyncQuestion, SyncStanding, SyncTone };

let standing: SyncStanding | null = null;
/** How often it was told: a read that a told one overtook is older than that. */
let told = 0;
let unfollow = () => {};
const watchers = new Set<() => void>();

function show(next: SyncStanding): void {
  if (JSON.stringify(next) === JSON.stringify(standing)) return;
  standing = next;
  for (const watcher of [...watchers]) watcher();
}

/** How it stands; `null` until that is read. The same object until it is another. */
export const syncStanding = (): SyncStanding | null => standing;

/** What a small badge flags of it: how many conflicts are to be decided, or that something
 *  else is not right. */
export function syncFlag(): number | '!' | undefined {
  if (standing === null || !standing.needs_you) return undefined;
  return standing.tone === 'conflict' ? standing.conflicts : '!';
}

/** Why a round failed, or was not begun, in words (`cal_core::sync_failure`). */
export function roundFailedSaid(err: unknown, t: (key: string) => string): string {
  const { code, message } = failureOf(err);
  return say(coreRule('sync_failure', code, message), t);
}

/** Ask again, and have everybody show it: after something that nobody tells of. */
export async function readSyncStanding(): Promise<void> {
  const before = told;
  const read = await hostCall('get_sync_status');
  if (told === before) show(read);
}

/** Hear when it is another. Answers how to stop. */
export function watchSyncStanding(watcher: () => void): () => void {
  if (watchers.size === 0) {
    unfollow = onHostEvent('sync_status', ({ said: _, urgent: __, report: ___, ...now }) => {
      told += 1;
      show(now);
    });
    readSyncStanding().catch((err: unknown) =>
      console.error('how the sync stands cannot be read', err),
    );
  }
  watchers.add(watcher);
  return () => {
    watchers.delete(watcher);
    if (watchers.size > 0) return;
    unfollow();
    standing = null;
  };
}
