import { afterEach, describe, expect, it, vi } from 'vitest';

import type { CalendarEvent } from '../api/types';

/**
 * What a delete of a meeting invited by file offers once it landed
 * (DESIGN-invitation-file.md, stage 7): its cancellation, made from the row
 * read before the delete, or the update of a series an occurrence left.
 * Nothing for any other meeting, and a delete that fails offers nothing.
 */

const calls = vi.hoisted(() => [] as string[]);
const stored = vi.hoisted(() => ({
  event: null as unknown,
  deletionWaits: false,
  deleteFails: false,
  rows: [] as unknown[],
  rowsFail: false,
}));
const invokeMock = vi.hoisted(() =>
  vi.fn((command: string) => {
    calls.push(command);
    if (command === 'get_event_by_id') return Promise.resolve(stored.event);
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: stored.rows, reach: { kind: 'complete' } });
    }
    if (command === 'invitation_series_rows') {
      return stored.rowsFail
        ? Promise.reject({ code: 'network', message: 'offline' })
        : Promise.resolve(stored.rows);
    }
    if (command === 'delete_event' && stored.deleteFails) {
      return Promise.reject({ code: 'network', message: 'offline' });
    }
    if (command === 'delete_event' && stored.deletionWaits) {
      return Promise.resolve({ ...(stored.event as CalendarEvent), pending: 'deleting' });
    }
    return Promise.resolve(null);
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

afterEach(() => {
  calls.length = 0;
  stored.event = null;
  stored.deletionWaits = false;
  stored.deleteFails = false;
  stored.rows = [];
  stored.rowsFail = false;
  invokeMock.mockClear();
});

const meeting = (extra: Partial<CalendarEvent> = {}): CalendarEvent =>
  ({
    id: 'series-1',
    calendar_id: 'cal-1',
    title: 'Jour fixe',
    start: '2026-12-01T09:00:00Z',
    end: '2026-12-01T10:00:00Z',
    all_day: false,
    reminders: [],
    attendees: ['lea@example.org'],
    etag: '"1"',
    invites_by_file: true,
    ...extra,
  }) as CalendarEvent;

async function offersOf(run: (m: typeof import('./invitationSendOffers')) => Promise<unknown>) {
  const offers = await import('./invitationSendOffers');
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

describe('deleteEventByUser', () => {
  it('reads the meeting first and offers its cancellation once it is deleted', async () => {
    stored.event = meeting();
    const seen = await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', false));
    expect(calls).toEqual(['get_event_by_id', 'delete_event']);
    expect(seen).toEqual([{ event: meeting(), offer: 'cancel' }]);
  });

  it("reads a series' changed occurrences first, for their own guests' cancellation", async () => {
    const series = meeting({ recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] } } as Partial<CalendarEvent>);
    stored.event = series;
    const own = { ...series, id: 'series-1::rid::2026-12-08T09:00:00Z', recurrence: null, attendees: ['carl@example.org'] };
    const same = { ...series, id: 'series-1::rid::2026-12-15T09:00:00Z', recurrence: null, attendees: ['Nobody'] };
    stored.rows = [own, same];
    const seen = await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', false));
    // Read as a send reads the series, from the provider where the cache
    // is not known to be whole (review round 1).
    expect(calls).toEqual(['get_event_by_id', 'invitation_series_rows', 'delete_event']);
    expect(seen).toEqual([{ event: series, offer: 'cancel', gone: [own] }]);
  });

  it('deletes and offers the cancellation when the occurrences cannot be read, and says so', async () => {
    const series = meeting({ recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] } } as Partial<CalendarEvent>);
    stored.event = series;
    stored.rowsFail = true;
    const seen = await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', false));
    expect(calls).toEqual(['get_event_by_id', 'invitation_series_rows', 'delete_event']);
    expect(seen).toEqual([{ event: series, offer: 'cancel', goneUnread: true }]);
  });

  it('offers nothing for a meeting its provider invites to, or without guests', async () => {
    stored.event = meeting({ invites_by_file: false });
    expect(await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', true))).toEqual([]);
    stored.event = meeting({ attendees: [] });
    expect(await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', false))).toEqual([]);
  });

  it('offers nothing when the delete failed', async () => {
    stored.event = meeting();
    stored.deleteFails = true;
    expect(await offersOf((m) => m.deleteEventByUser('series-1', 'cal-1', false))).toEqual([]);
  });

  it('hands back an event whose deletion waits, and offers nothing for it', async () => {
    stored.event = meeting();
    stored.deletionWaits = true;
    let kept: CalendarEvent | null = null;
    const seen = await offersOf(async (m) => {
      kept = await m.deleteEventByUser('series-1', 'cal-1', false, { mayWait: true });
    });
    expect(kept).toMatchObject({ id: 'series-1', pending: 'deleting' });
    expect(seen).toEqual([]);
    const sent = invokeMock.mock.calls.find(([command]) => command === 'delete_event');
    expect((sent as unknown[])[1]).toMatchObject({ id: 'series-1', mayWait: true });
  });
});

describe('skipOccurrenceByUser', () => {
  // Toni, 2026-11-29: "Absage nur dieses Vorkommens".
  it('offers the cancellation of that occurrence alone, to its guests', async () => {
    stored.event = meeting();
    const row = meeting({ id: 'series-1::rid::2026-12-08T09:00:00Z', attendees: ['carl@example.org'] });
    const seen = await offersOf((m) =>
      m.skipOccurrenceByUser('series-1', '2026-12-08T09:00:00Z', 'cal-1', false, row),
    );
    expect(calls).toEqual(['get_event_by_id', 'add_event_exdate']);
    expect(seen).toEqual([
      {
        event: meeting(),
        offer: 'cancel',
        occurrence: { slot: '2026-12-08T09:00:00Z', row },
      },
    ]);
  });

  it('offers nothing where that occurrence has nobody with an address', async () => {
    stored.event = meeting();
    const row = meeting({ id: 'series-1::rid::2026-12-08T09:00:00Z', attendees: ['Nobody'] });
    const seen = await offersOf((m) =>
      m.skipOccurrenceByUser('series-1', '2026-12-08T09:00:00Z', 'cal-1', false, row),
    );
    expect(seen).toEqual([]);
  });

  it('takes the series at that slot for a row that is not the occurrence', async () => {
    // The phone's editor holds the series itself (review round 1).
    stored.event = meeting();
    const seen = await offersOf((m) =>
      m.skipOccurrenceByUser('series-1', '2026-12-08T09:00:00Z', 'cal-1', false, meeting()),
    );
    const offered = seen[0] as { occurrence: { row: { start?: string } } };
    expect(offered.occurrence.row.start).not.toBe(meeting().start);
  });

  it('takes the series at that slot where no row is given', async () => {
    stored.event = meeting();
    const seen = await offersOf((m) =>
      m.skipOccurrenceByUser('series-1', '2026-12-08T09:00:00Z', 'cal-1', false, undefined),
    );
    const offered = seen[0] as { occurrence: { slot: string; row: { attendees: string[] } } };
    expect(offered.occurrence.slot).toBe('2026-12-08T09:00:00Z');
    expect(offered.occurrence.row.attendees).toEqual(meeting().attendees);
  });
});
