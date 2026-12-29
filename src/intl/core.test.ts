import { describe, expect, it, vi } from 'vitest';

import { compareTitles, coreDoor, coreRule, type CoreDoor } from '@aperio/shared';

import { watchCore } from '../testing/watchCore';

/** The one way from the frontends into the core's rules (`shared/core.ts`). */
describe('the door to the core', () => {
  it('asks a rule by its name and reads its answer', () => {
    expect(coreRule('is_important', 'high')).toBe(true);
    expect(coreRule('canonical_zone', 'europe/berlin')).toBe('Europe/Berlin');
    expect(coreRule('canonical_zone', 'Atlantis')).toBeNull();
    expect(coreRule('task_i18n_keys').status.open).toMatch(/^[a-z]/i);
  });

  it('hands the arguments on in their order, and none as null', () => {
    const asked: [string, readonly unknown[]][] = [];
    const stop = watchCore((rule, args) => asked.push([rule, args]));
    try {
      coreRule('days_until_deadline', '2026-05-21', '2026-05-20');
      coreRule('listed_zone_labels');
    } finally {
      stop();
    }
    coreRule('is_important', 'low');
    expect(asked).toEqual([
      ['days_until_deadline', ['2026-05-21', '2026-05-20']],
      ['listed_zone_labels', []],
    ]);
  });

  it('says which rule a call went wrong with', () => {
    expect(() => coreDoor().rule('prioritise', '[]')).toThrow(/prioritise/);
    expect(() => coreDoor().rule('is_important', '["urgent"]')).toThrow(/is_important/);
  });

  // A module graph of its own, in which nothing has installed the core: the
  // state a frontend is in that forgets to.
  it('refuses loudly before a frontend installed it', async () => {
    vi.resetModules();
    const shared = await import('../../shared');
    expect(() => shared.coreRule('is_important', 'high')).toThrow(/installCore/);
    expect(() => shared.compareNames('a', 'b')).toThrow(/installCore/);
    // Nor may a caller swallow that as "the device has no zone" or as a rule
    // without a last day.
    expect(() => shared.localTimeZone()).toThrow(/installCore/);
    expect(() =>
      shared.lastOccurrenceDayKey({
        id: 'e',
        start: '2026-06-15T07:00:00.000Z',
        end: '2026-06-15T08:00:00.000Z',
        recurrence: { rrule: 'FREQ=WEEKLY;UNTIL=20261231T235959Z', exceptions: [] },
        tzid: 'Europe/Berlin',
      }),
    ).toThrow(/installCore/);
  });

  it('orders in the language the door names at each comparison', async () => {
    vi.resetModules();
    const shared = await import('../../shared');
    const tags: string[] = [];
    let language = 'de';
    const door: CoreDoor = {
      ...coreDoor(),
      compareTitles: (_a, _b, languageTag) => {
        tags.push(languageTag);
        return 0;
      },
      languageTag: () => language,
    };
    shared.installCore(door);
    shared.compareTitles('a', 'b');
    language = 'en';
    shared.compareTitles('a', 'b');
    expect(tags).toEqual(['de', 'en']);
    // This file's own graph kept the core of the suite.
    expect(compareTitles('Kapitel 2', 'Kapitel 10')).toBe(-1);
  });
});
