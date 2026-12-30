import { beforeEach, expect, it, vi } from 'vitest';

import {
  hostTold,
  installHost,
  readSyncStanding,
  syncStanding,
  watchSyncStanding,
  type SyncStanding,
} from '@aperio/shared';

import { hostThat } from '@aperio/shared/testing/host';
import { aStanding, newsOf } from '@aperio/shared/testing/syncStanding';

/** What the host answers next, once the test lets it. */
let answers: ((standing: SyncStanding) => void)[] = [];

beforeEach(() => {
  answers = [];
  installHost(
    hostThat({
      get_sync_status: () => new Promise((resolve) => answers.push(resolve)),
    }),
  );
});

const settled = () => new Promise((resolve) => setTimeout(resolve));

it('is what was told last, also where a read is answered after that', async () => {
  const heard = vi.fn();
  const stop = watchSyncStanding(heard);
  expect(syncStanding()).toBeNull();
  const runs = aStanding({ in_flight: true, tone: 'uploading' });
  hostTold({ kind: 'sync_status', of: newsOf(runs) });
  answers[0](aStanding());
  await settled();
  expect(syncStanding()).toEqual(runs);
  expect(heard).toHaveBeenCalledTimes(1);

  // Asked again, it is what the host says now; the same is no news.
  const read = readSyncStanding();
  answers[1](aStanding());
  await read;
  expect(syncStanding()).toEqual(aStanding());
  hostTold({ kind: 'sync_status', of: newsOf(aStanding()) });
  expect(heard).toHaveBeenCalledTimes(2);

  // Nobody watches: what is known grows old unheard.
  stop();
  expect(syncStanding()).toBeNull();
});
