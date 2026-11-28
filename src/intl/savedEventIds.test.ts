import { afterAll, afterEach, describe, expect, it } from 'vitest';

import { followSavedEventId, noteSavedEvent, onSavedEventIdChange, type SavedEventIdChange } from '@aperio/shared';

/**
 * An event a save in place gave a new id (Exchange folds its ChangeKey into
 * the id): the API clients report it, and whoever holds the event by id
 * follows (Toni's manual round, 2026-11-28).
 */
const heard: SavedEventIdChange[] = [];
const stop = onSavedEventIdChange((change) => heard.push(change));
afterEach(() => {
  heard.length = 0;
});
afterAll(() => stop());

describe('noteSavedEvent', () => {
  it('reports a series that came back under a new id', () => {
    noteSavedEvent({ id: 'ews:A|ck1', calendar_id: 'work' }, { id: 'ews:A|ck2', calendar_id: 'work' });
    expect(heard).toEqual([{ calendarId: 'work', from: 'ews:A|ck1', to: 'ews:A|ck2' }]);
  });

  it('reports the series of a saved occurrence', () => {
    noteSavedEvent(
      { id: 'ews:A|ck1::rid::2026-08-17T08:00:00+00:00', calendar_id: 'work' },
      { id: 'ews:A|ck2::rid::2026-08-17T08:00:00+00:00', calendar_id: 'work' },
    );
    expect(heard).toEqual([{ calendarId: 'work', from: 'ews:A|ck1', to: 'ews:A|ck2' }]);
  });

  it('says nothing for a save that kept its id, or a move to another calendar', () => {
    noteSavedEvent({ id: 'ev-a', calendar_id: 'work' }, { id: 'ev-a', calendar_id: 'work' });
    noteSavedEvent({ id: 'ev-a', calendar_id: 'work' }, { id: 'ev-b', calendar_id: 'private' });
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
  const change = { calendarId: 'work', from: 'ews:A|ck1', to: 'ews:A|ck2' };

  it('renames the series and keeps an occurrence its own part', () => {
    expect(followSavedEventId({ id: 'ews:A|ck1', calendar_id: 'work' }, change).id).toBe('ews:A|ck2');
    expect(
      followSavedEventId({ id: 'ews:A|ck1::rid::2026-08-17T08:00:00+00:00', calendar_id: 'work' }, change).id,
    ).toBe('ews:A|ck2::rid::2026-08-17T08:00:00+00:00');
    const occurrence = { id: 'ews:A|ck1@2026-08-17', series_id: 'ews:A|ck1', calendar_id: 'work' };
    expect(followSavedEventId(occurrence, change)).toEqual({
      id: 'ews:A|ck2@2026-08-17',
      series_id: 'ews:A|ck2',
      calendar_id: 'work',
    });
  });

  it('leaves any other event alone, the same object', () => {
    const other = { id: 'ews:B|ck1', calendar_id: 'work' };
    const elsewhere = { id: 'ews:A|ck1', calendar_id: 'private' };
    expect(followSavedEventId(other, change)).toBe(other);
    expect(followSavedEventId(elsewhere, change)).toBe(elsewhere);
  });
});
