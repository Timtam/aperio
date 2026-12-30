import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { hostTold, installHost, OpenDay, watchDayNotes, type DayNote } from '@aperio/shared';
import { hostThat } from '@aperio/shared/testing/host';

/** What the frontends make of the day markers (`shared/dayMarkers.ts`). How a day reads
 *  is tested in `cal_core::day_marker`. */

const stops: (() => void)[] = [];
afterEach(() => stops.splice(0).forEach((stop) => stop()));

/** Answers that come when they are told to, in the order they were asked for. */
function held<T>() {
  const waiting: { answer: (value: T) => void; fail: (why: Error) => void }[] = [];
  const ask = vi.fn(
    (_taken: unknown) =>
      new Promise<T>((answer, fail) => waiting.push({ answer, fail })),
  );
  return { ask, waiting };
}
const settled = () => new Promise((resolve) => setTimeout(resolve));

describe('the notes of the days in view', () => {
  const note = (day: string, symbols: string): DayNote => ({ day, symbols, spoken: [] });
  const { ask, waiting } = held<DayNote[]>();
  const shown: string[][] = [];
  beforeEach(() => {
    ask.mockClear();
    waiting.length = 0;
    shown.length = 0;
    installHost(hostThat({ day_notes: ask }));
    const show = (notes: ReadonlyMap<string, DayNote>) =>
      void shown.push([...notes].map(([day, { symbols }]) => `${day} ${symbols}`));
    stops.push(watchDayNotes('2026-05-01', '2026-05-31', show));
  });

  it('are read once for all of them, and again with every change', async () => {
    expect(ask.mock.calls).toEqual([[{ from: '2026-05-01', to: '2026-05-31' }]]);
    waiting[0].answer([note('2026-05-02', 'S')]);
    await settled();
    hostTold({ kind: 'day_markers' });
    waiting[1].answer([]);
    await settled();
    expect(shown).toEqual([['2026-05-02 S'], []]);
  });

  it('are never those of a read that a later one overtook', async () => {
    hostTold({ kind: 'day_markers' });
    waiting[1].answer([note('2026-05-02', 'new')]);
    await settled();
    waiting[0].answer([note('2026-05-02', 'old')]);
    await settled();
    expect(shown).toEqual([['2026-05-02 new']]);
  });

  it('stay where a read fails, and where nobody looks any more', async () => {
    waiting[0].fail(new Error('locked'));
    await settled();
    hostTold({ kind: 'day_markers' });
    stops.pop()?.();
    waiting[1].answer([note('2026-05-02', 'S')]);
    await settled();
    hostTold({ kind: 'day_markers' });
    expect(shown).toEqual([]);
    expect(ask).toHaveBeenCalledTimes(2);
  });
});

describe('the ticks of a day', () => {
  const log = held<{ markers: string[] }>();
  const mark = held<null>();
  const shown: string[] = [];
  let day: OpenDay;
  beforeEach(async () => {
    for (const { ask, waiting } of [log, mark]) {
      ask.mockClear();
      waiting.length = 0;
    }
    shown.length = 0;
    installHost(hostThat({ day_log: log.ask, mark_day: mark.ask }));
    day = new OpenDay('2026-05-02', (ticked) => void shown.push([...ticked].join(' ')));
    stops.push(() => day.close());
    const read = day.read();
    log.waiting[0].answer({ markers: ['sport'] });
    await read;
  });

  it('are shown before they are kept, and as they are kept', async () => {
    const ticks = [day.tick('sun'), day.tick('sport')];
    expect(shown).toEqual(['sport', 'sport sun', 'sun']);
    expect(mark.ask.mock.calls).toEqual([
      [{ day: '2026-05-02', marker: 'sun', marked: true }],
      [{ day: '2026-05-02', marker: 'sport', marked: false }],
    ]);
    mark.waiting[0].answer(null);
    await ticks[0];
    // The second is still on its way: a read now would bring back the box it cleared.
    expect(log.ask).toHaveBeenCalledTimes(1);
    mark.waiting[1].answer(null);
    await ticks[1];
    log.waiting[1].answer({ markers: ['sun', 'read'] });
    await settled();
    expect(shown.at(-1)).toBe('sun read');
  });

  it('are not undone by a read from before', async () => {
    hostTold({ kind: 'day_markers' });
    const tick = day.tick('sun');
    mark.waiting[0].answer(null);
    await tick;
    log.waiting[1].answer({ markers: ['sport'] });
    await settled();
    expect(shown.at(-1)).toBe('sport sun');
    log.waiting[2].answer({ markers: ['sport', 'sun'] });
    await settled();
    expect(shown).toEqual(['sport', 'sport sun', 'sport sun']);
  });

  it('are taken back one by one where they fail', async () => {
    const [lost, kept] = [day.tick('sun'), day.tick('read')];
    mark.waiting[0].fail(new Error('locked'));
    await expect(lost).rejects.toThrow('locked');
    expect(shown.at(-1)).toBe('sport read');
    mark.waiting[1].answer(null);
    await kept;
  });

  it('come from another device too, until the dialog is closed', async () => {
    hostTold({ kind: 'day_markers' });
    log.waiting[1].answer({ markers: [] });
    await settled();
    expect(shown.at(-1)).toBe('');
    const tick = day.tick('sun');
    day.close();
    mark.waiting[0].answer(null);
    await tick;
    log.waiting.at(-1)?.answer({ markers: ['read'] });
    await settled();
    hostTold({ kind: 'day_markers' });
    expect(shown.at(-1)).toBe('sun');
  });
});
