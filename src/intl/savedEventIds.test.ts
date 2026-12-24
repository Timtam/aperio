import { afterAll, afterEach, describe, expect, it, vi } from 'vitest';

import {
  currentSeriesId,
  followSavedEventId,
  groupHolding,
  isUngrouped,
  noteSavedEvent,
  onSavedEventIdChange,
  savedSeriesKeys,
  seriesIdAfterSave,
  type EventGroup,
  type SavedEventIdChange,
  type SeriesKey,
} from '@aperio/shared';

/**
 * An event a save gave a new id (Exchange folds its ChangeKey into the id)
 * or a new calendar: the API clients report it, and whoever holds the event
 * by id follows (Toni's manual round, 2026-11-28).
 */
const heard: SavedEventIdChange[] = [];
const stop = onSavedEventIdChange((change) => heard.push(change));
afterEach(() => {
  heard.length = 0;
});
afterAll(() => stop());

const rid = '::rid::2026-08-17T08:00:00+00:00';

describe('noteSavedEvent', () => {
  it('reports a series that came back under a new id', () => {
    noteSavedEvent({ id: 'M:A|ck1', calendar_id: 'work' }, { id: 'M:A|ck2', calendar_id: 'work' });
    expect(heard).toEqual([
      { fromCalendar: 'work', from: 'M:A|ck1', toCalendar: 'work', to: 'M:A|ck2' },
    ]);
  });

  it('reports the series of an occurrence saved under its new id', () => {
    noteSavedEvent(
      { id: `M:A|ck1${rid}`, calendar_id: 'work' },
      { id: `M:A|ck2${rid}`, calendar_id: 'work' },
    );
    expect(heard).toEqual([
      { fromCalendar: 'work', from: 'M:A|ck1', toCalendar: 'work', to: 'M:A|ck2' },
    ]);
  });

  it('reports a move to another calendar, from the calendar it was loaded from', () => {
    noteSavedEvent({ id: 'ev-a', calendar_id: 'private' }, { id: 'ev-b', calendar_id: 'private' }, 'work');
    expect(heard).toEqual([
      { fromCalendar: 'work', from: 'ev-a', toCalendar: 'private', to: 'ev-b' },
    ]);
  });

  it('says nothing for an occurrence that came back as an event of its own', () => {
    // Exchange detaches an exception it will not move past a neighbour: the
    // single is a new appointment, not the series under a new name.
    noteSavedEvent({ id: `M:A|ck1${rid}`, calendar_id: 'work' }, { id: 'S:B|ck1', calendar_id: 'work' });
    expect(heard).toEqual([]);
  });

  it('says nothing for a save that kept its id and calendar', () => {
    noteSavedEvent({ id: 'ev-a', calendar_id: 'work' }, { id: 'ev-a', calendar_id: 'work' }, 'work');
    noteSavedEvent({ id: 'ev-a', calendar_id: 'work' }, { id: 'ev-a', calendar_id: 'work' });
    expect(heard).toEqual([]);
  });

  it('says nothing, and does not throw, for a save without an answer row', () => {
    expect(() => noteSavedEvent({ id: 'ev-a', calendar_id: 'work' }, undefined)).not.toThrow();
    expect(heard).toEqual([]);
  });

  it('stops after the unsubscribe', () => {
    const late: SavedEventIdChange[] = [];
    const off = onSavedEventIdChange((change) => late.push(change));
    off();
    noteSavedEvent({ id: 'x|1', calendar_id: 'work' }, { id: 'x|2', calendar_id: 'work' });
    expect(late).toEqual([]);
  });
});

describe('followSavedEventId', () => {
  const change = { fromCalendar: 'work', from: 'M:A|ck1', toCalendar: 'work', to: 'M:A|ck2' };

  it('renames the series and keeps an occurrence its own part', () => {
    expect(followSavedEventId({ id: 'M:A|ck1', calendar_id: 'work' }, change).id).toBe('M:A|ck2');
    expect(followSavedEventId({ id: `M:A|ck1${rid}`, calendar_id: 'work' }, change).id).toBe(
      `M:A|ck2${rid}`,
    );
    const occurrence = { id: 'M:A|ck1@2026-08-17', series_id: 'M:A|ck1', calendar_id: 'work' };
    expect(followSavedEventId(occurrence, change)).toEqual({
      id: 'M:A|ck2@2026-08-17',
      series_id: 'M:A|ck2',
      calendar_id: 'work',
    });
  });

  it('moves the event with its series to the other calendar', () => {
    const moved = { fromCalendar: 'work', from: 'ev-a', toCalendar: 'private', to: 'ev-b' };
    expect(followSavedEventId({ id: 'ev-a', calendar_id: 'work' }, moved)).toEqual({
      id: 'ev-b',
      calendar_id: 'private',
    });
  });

  it('leaves any other event alone, the same object', () => {
    const other = { id: 'M:B|ck1', calendar_id: 'work' };
    const elsewhere = { id: 'M:A|ck1', calendar_id: 'private' };
    expect(followSavedEventId(other, change)).toBe(other);
    expect(followSavedEventId(elsewhere, change)).toBe(elsewhere);
  });
});

describe('currentSeriesId', () => {
  const held = { id: 'M:A|ck1', calendar_id: 'work' };

  it('asks under the id the lookup answers with, and reports a newer one', async () => {
    const id = await currentSeriesId(held, async (asked, calendarId) => {
      expect([asked, calendarId]).toEqual(['M:A|ck1', 'work']);
      return { id: 'M:A|ck2', calendar_id: 'work' };
    });
    expect(id).toBe('M:A|ck2');
    expect(heard).toEqual([
      { fromCalendar: 'work', from: 'M:A|ck1', toCalendar: 'work', to: 'M:A|ck2' },
    ]);
  });

  it('keeps the id held when the lookup finds nothing, fails, or finds it unchanged', async () => {
    expect(await currentSeriesId(held, async () => null)).toBe('M:A|ck1');
    expect(
      await currentSeriesId(held, async () => {
        throw new Error('offline');
      }),
    ).toBe('M:A|ck1');
    expect(await currentSeriesId(held, async () => held)).toBe('M:A|ck1');
    expect(
      await currentSeriesId(held, async () => ({ id: 'M:A|ck2', calendar_id: 'private' })),
    ).toBe('M:A|ck1');
    expect(heard).toEqual([]);
  });
});

describe('seriesIdAfterSave', () => {
  const target = { calendar_id: 'work', event_id: 'S:X|ck1' };

  it('names the copy by the id its save came back under', () => {
    expect(seriesIdAfterSave(target, { id: 'S:X|ck2', calendar_id: 'work' })).toBe('S:X|ck2');
    expect(seriesIdAfterSave(target, { id: 'M:X|ck2', calendar_id: 'work' })).toBe('M:X|ck2');
  });

  it('keeps the old id without an answer row, or for a row in another calendar', () => {
    expect(seriesIdAfterSave(target, undefined)).toBe('S:X|ck1');
    expect(seriesIdAfterSave(target, { id: 'ev-9', calendar_id: 'private' })).toBe('S:X|ck1');
  });
});

describe('savedSeriesKeys and groupHolding', () => {
  const group = (id: string, members: Array<[string, string]>): EventGroup =>
    ({
      id,
      members: members.map(([calendar_id, event_id]) => ({ calendar_id, event_id })),
    }) as unknown as EventGroup;

  it('asks where the saves left the series first, then where it was sent', () => {
    const saved = { id: 'M:A|ck1', calendar_id: 'work' };
    const changes = [
      { fromCalendar: 'work', from: 'M:A|ck1', toCalendar: 'work', to: 'M:A|ck2' },
      { fromCalendar: 'work', from: 'M:A|ck2', toCalendar: 'work', to: 'M:A|ck3' },
    ];
    expect(savedSeriesKeys(saved, changes)).toEqual([
      { calendar_id: 'work', event_id: 'M:A|ck3' },
      { calendar_id: 'work', event_id: 'M:A|ck1' },
    ]);
    expect(savedSeriesKeys(saved, [])).toEqual([{ calendar_id: 'work', event_id: 'M:A|ck1' }]);
  });

  it('finds the group under the first key it holds, as the anchor', () => {
    const keys = [
      { calendar_id: 'work', event_id: 'M:A|ck2' },
      { calendar_id: 'work', event_id: 'M:A|ck1' },
    ];
    const followed = group('g1', [['work', 'M:A|ck2'], ['private', 'ev-b']]);
    expect(groupHolding([followed], keys)).toEqual({ group: followed, anchor: keys[0] });
    // A member the host kept on the old id (the new one was taken).
    const stayed = group('g2', [['work', 'M:A|ck1'], ['private', 'ev-b']]);
    expect(groupHolding([stayed], keys)).toEqual({ group: stayed, anchor: keys[1] });
    expect(groupHolding([], keys)).toBeNull();
  });

  it('lets a save wait only of an event that no group holds', async () => {
    const occurrence = { id: 'M:A|ck1@2026-08-17', series_id: 'M:A|ck1', calendar_id: 'work' };
    const read = vi.fn((_keys: SeriesKey[]) => Promise.resolve<EventGroup[]>([]));
    expect(await isUngrouped(occurrence, read)).toBe(true);
    expect(read).toHaveBeenCalledWith([{ calendar_id: 'work', event_id: 'M:A|ck1' }]);
    read.mockResolvedValue([group('g1', [['work', 'M:A|ck1'], ['private', 'ev-b']])]);
    expect(await isUngrouped(occurrence, read)).toBe(false);
    // Not where it cannot be told.
    read.mockRejectedValue(new Error('locked'));
    expect(await isUngrouped(occurrence, read)).toBe(false);
  });
});
