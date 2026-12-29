import { afterAll, afterEach, describe, expect, it } from 'vitest';

import {
  followSavedEventId,
  noteSavedEvent,
  onSavedEventIdChange,
  type SavedEventIdChange,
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
