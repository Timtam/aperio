import { beforeEach, describe, expect, it, vi } from 'vitest';
import { dayWindowEdit, dayWindowWrites } from '@aperio/shared';

/**
 * The phone's "Visible hours" (Settings → General): one edge is set through
 * `editDayWindow` in `mobile/src/state/taskBehaviour.ts`, which asks the core
 * where the other edge goes (`dayWindowEdit`, as the desktop panel does),
 * against the window as STORED, and writes the keys the core says
 * (`dayWindowWrites`, as the desktop provider does): a key whose value moves or
 * whose stored text spells something else, in the order that keeps every pair
 * on the way a window, nothing while a read fails. Each key syncs on its own
 * and the later write wins, so writing an untouched edge back would undo a
 * change another device made to it. The phone has no test runner of its own,
 * so its module runs here.
 */

const h = vi.hoisted(() => ({
  prefs: new Map<string, string>(),
  writes: [] as [string, string][],
  failing: null as string | null,
  failingWrite: null as string | null,
}));

// The real door, watched: the phone must ask it and follow its answer.
vi.mock('@aperio/shared', async (importOriginal) => {
  const real = await importOriginal<typeof import('@aperio/shared')>();
  return {
    ...real,
    dayWindowEdit: vi.fn(real.dayWindowEdit),
    dayWindowWrites: vi.fn(real.dayWindowWrites),
  };
});

vi.mock('../../mobile/src/api/prefs', () => ({
  getUserPref: (key: string) =>
    key === h.failing
      ? Promise.reject(new Error('read failed'))
      : Promise.resolve(h.prefs.get(key) ?? null),
  setUserPref: (key: string, value: string) => {
    if (key === h.failingWrite) return Promise.reject(new Error('write failed'));
    h.writes.push([key, value]);
    h.prefs.set(key, value);
    return Promise.resolve();
  },
}));

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_BEHAVIOUR = '../../mobile/src/state/taskBehaviour';

interface Edited {
  startMin: number;
  endMin: number;
  moved: 'start' | 'end' | null;
  saved: boolean;
}
interface BehaviourModule {
  editDayWindow(edge: 'start' | 'end', value: number): Promise<Edited>;
}

const START = 'calendar.dayStartMin';
const END = 'calendar.dayEndMin';

async function phone(): Promise<BehaviourModule> {
  return (await import(/* @vite-ignore */ PHONE_BEHAVIOUR)) as BehaviourModule;
}

function stored(start: string | null, end: string | null) {
  h.failing = null;
  h.failingWrite = null;
  vi.mocked(dayWindowEdit).mockClear();
  vi.mocked(dayWindowWrites).mockClear();
  h.prefs.clear();
  if (start != null) h.prefs.set(START, start);
  if (end != null) h.prefs.set(END, end);
  h.writes = [];
}

beforeEach(() => stored(null, null));

describe("the phone's visible hours", () => {
  it('moves the end after a start set past it, and writes both, the end first', async () => {
    stored('420', '1080');
    const edited = await (await phone()).editDayWindow('start', 1200);
    expect(edited).toEqual({ startMin: 1200, endMin: 1230, moved: 'end', saved: true });
    // 07:00-20:30 first, then 20:00-20:30: every step reads as a window.
    expect(h.writes).toEqual([
      [END, '1230'],
      [START, '1200'],
    ]);
  });

  it('asks the core with the stored window and the edge, and follows its answer', async () => {
    stored('420', '1080');
    vi.mocked(dayWindowEdit).mockReturnValueOnce({ startMin: 600, endMin: 660, moved: 'end' });
    const edited = await (await phone()).editDayWindow('start', 480);
    expect(dayWindowEdit).toHaveBeenCalledWith(420, 1080, 'start', 480);
    expect(edited).toEqual({ startMin: 600, endMin: 660, moved: 'end', saved: true });
    expect(h.prefs.get(START)).toBe('600');
    expect(h.prefs.get(END)).toBe('660');
  });

  it('asks the core which keys to write, and writes what it answers', async () => {
    stored('420', '1080');
    vi.mocked(dayWindowWrites).mockReturnValueOnce([{ edge: 'end', text: '999' }]);
    await (await phone()).editDayWindow('start', 480);
    expect(dayWindowWrites).toHaveBeenCalledWith({ start: '420', end: '1080' }, 480, 1080);
    expect(h.writes).toEqual([[END, '999']]);
  });

  it('stops when the first write fails, and answers the window the store holds', async () => {
    stored('420', '1080');
    h.failingWrite = END;
    const edited = await (await phone()).editDayWindow('start', 1200);
    // The start alone would store 20:00-18:00, which reads as the whole day.
    expect(h.writes).toEqual([]);
    expect(h.prefs.get(START)).toBe('420');
    expect(h.prefs.get(END)).toBe('1080');
    // Never "end adjusted to 20:30" for an edit the store did not take.
    expect(edited).toEqual({ startMin: 420, endMin: 1080, moved: null, saved: false });
  });

  it('answers what the store holds when the second write fails', async () => {
    stored('420', '1080');
    h.failingWrite = START;
    const edited = await (await phone()).editDayWindow('start', 1200);
    expect(h.writes).toEqual([[END, '1230']]);
    expect(edited).toEqual({ startMin: 420, endMin: 1230, moved: null, saved: false });
  });

  it('moves the start before an end set onto it', async () => {
    stored('420', '1080');
    const edited = await (await phone()).editDayWindow('end', 420);
    expect(edited).toEqual({ startMin: 390, endMin: 420, moved: 'start', saved: true });
    expect(h.writes).toEqual([
      [START, '390'],
      [END, '420'],
    ]);
  });

  it('writes only the edge that changed', async () => {
    stored('420', '1080');
    const edited = await (await phone()).editDayWindow('start', 480);
    expect(edited).toEqual({ startMin: 480, endMin: 1080, moved: null, saved: true });
    expect(h.writes).toEqual([[START, '480']]);
  });

  it('writes nothing when the time picked is the one stored', async () => {
    stored('420', '1080');
    await (await phone()).editDayWindow('start', 420);
    expect(h.writes).toEqual([]);
  });

  it('edits the stored window, not one the screen read before a sync round', async () => {
    // Another device moved the end to 22:00 after the screen read 18:00.
    stored('420', '1320');
    const edited = await (await phone()).editDayWindow('start', 1140);
    expect(edited).toEqual({ startMin: 1140, endMin: 1320, moved: null, saved: true });
    expect(h.writes).toEqual([[START, '1140']]);
    expect(h.prefs.get(END)).toBe('1320');
  });

  it('writes both edges where the stored pair reads as the whole day', async () => {
    // Out of order, so read as 00:00 to 24:00; the end must be written too,
    // or the new start would sit after the stored end again.
    stored('1080', '420');
    const edited = await (await phone()).editDayWindow('start', 600);
    expect(edited).toEqual({ startMin: 600, endMin: 1440, moved: null, saved: true });
    expect(h.writes).toEqual([
      [START, '600'],
      [END, '1440'],
    ]);
  });

  it('starts from the whole day when nothing is stored, and leaves the start unstored', async () => {
    const edited = await (await phone()).editDayWindow('end', 1320);
    expect(edited).toEqual({ startMin: 0, endMin: 1320, moved: null, saved: true });
    // 00:00 is what an unstored start reads as: writing it would stamp it
    // newer than a start another device set and this one has not pulled yet.
    expect(h.writes).toEqual([[END, '1320']]);
  });

  it('writes nothing while the read of an edge fails', async () => {
    stored('420', '1080');
    h.failing = END;
    const edited = await (await phone()).editDayWindow('start', 1200);
    // The end reads as its default: writing it would put 24:00 over the
    // stored 18:00 on every device, and the start alone would store 20:00 to
    // 18:00, which reads as the whole day.
    expect(h.writes).toEqual([]);
    expect(h.prefs.get(START)).toBe('420');
    expect(edited.saved).toBe(false);
    expect(edited.moved).toBeNull();
  });

  it('runs two quick picks one after the other', async () => {
    stored('420', '1080');
    const m = await phone();
    const [first, second] = await Promise.all([
      m.editDayWindow('start', 1200),
      m.editDayWindow('end', 1260),
    ]);
    expect(first).toEqual({ startMin: 1200, endMin: 1230, moved: 'end', saved: true });
    // The second read what the first wrote: 20:00 to 20:30, end set to 21:00.
    expect(second).toEqual({ startMin: 1200, endMin: 1260, moved: null, saved: true });
    expect(h.prefs.get(START)).toBe('1200');
    expect(h.prefs.get(END)).toBe('1260');
  });
});
