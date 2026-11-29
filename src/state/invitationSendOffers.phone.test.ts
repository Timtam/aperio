import { afterEach, describe, expect, it, vi } from 'vitest';

/**
 * What a delete of a meeting invited by file offers on the phone
 * (DESIGN-invitation-file.md, stage 7), run here because the phone has no
 * test runner: the cancellation once a meeting is deleted, the cancellation
 * of an occurrence taken out of a series, nothing for any other meeting or a
 * failed delete. Mirrors `invitationSendOffers.test.ts`.
 *
 * Loaded through a path the type checker does not follow: the desktop's tsc
 * must not pull the phone's module graph in (CI has no mobile packages).
 */
const OFFERS_MODULE = '../../mobile/src/state/invitationSendOffers';

const api = vi.hoisted(() => ({
  calls: [] as string[],
  event: null as unknown,
  deleteFails: false,
}));
vi.mock('../../mobile/src/api/calendar', () => ({
  getEventById: async () => {
    api.calls.push('read');
    return api.event;
  },
  deleteEvent: async () => {
    api.calls.push('delete');
    if (api.deleteFails) throw new Error('offline');
  },
  addEventExdate: async () => {
    api.calls.push('skip');
  },
}));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => undefined }));

interface Offers {
  onInvitationSendOffer: (listener: (offer: unknown) => void) => () => void;
  deleteEventByUser: (id: string, calendarId: string, notify: boolean) => Promise<void>;
  skipOccurrenceByUser: (
    id: string,
    occurrence: string,
    calendarId: string,
    notify: boolean,
    row?: unknown,
  ) => Promise<void>;
}

afterEach(() => {
  api.calls.length = 0;
  api.event = null;
  api.deleteFails = false;
});

const meeting = (extra: Record<string, unknown> = {}) => ({
  id: 'series-1',
  calendar_id: 'cal-1',
  title: 'Jour fixe',
  attendees: ['lea@example.org'],
  invites_by_file: true,
  ...extra,
});

async function offersOf(run: (m: Offers) => Promise<void>) {
  const offers = (await import(/* @vite-ignore */ OFFERS_MODULE)) as Offers;
  const seen: unknown[] = [];
  const stop = offers.onInvitationSendOffer((offer) => seen.push(offer));
  try {
    await run(offers).catch(() => undefined);
    await new Promise((resolve) => setTimeout(resolve, 5));
  } finally {
    stop();
  }
  return seen;
}

describe('phone: deleteEventByUser', () => {
  it('reads the meeting first and offers its cancellation once it is deleted', async () => {
    api.event = meeting();
    const seen = await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', false));
    expect(api.calls).toEqual(['read', 'delete']);
    expect(seen).toEqual([{ event: meeting(), offer: 'cancel' }]);
  });

  it('offers nothing for another meeting, or when the delete failed', async () => {
    api.event = meeting({ invites_by_file: false });
    expect(await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', true))).toEqual([]);
    api.event = meeting();
    api.deleteFails = true;
    expect(await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', false))).toEqual([]);
  });
});

describe('phone: skipOccurrenceByUser', () => {
  it('offers the cancellation of that occurrence alone once the gap is written', async () => {
    api.event = meeting();
    // A changed occurrence's own row, with its own guests.
    const row = meeting({
      id: 'series-1::rid::2026-12-08T09:00:00Z',
      attendees: ['carl@example.org'],
    });
    const seen = await offersOf((m) =>
      m.skipOccurrenceByUser('series-1', '2026-12-08T09:00:00Z', 'cal-1', false, row),
    );
    expect(api.calls).toEqual(['read', 'skip']);
    expect(seen).toEqual([
      { event: meeting(), offer: 'cancel', occurrence: { slot: '2026-12-08T09:00:00Z', row } },
    ]);
  });
});
