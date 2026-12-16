import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { beforeEach, describe, expect, it, vi } from 'vitest';

import { BIRTHDAY_EVENT_PREFIX } from '@aperio/shared';

/**
 * How the phone's search opens an event (DESIGN-event-time-zone.md, „Nach
 * Stufe 3: kleine Reste“, R4): through `editEventWithScope`, as the calendar
 * and the agenda open a row, run here because the phone has no test runner.
 * A search hit is a stored row: a series, a single, or an occurrence the
 * provider changed on its own (`::rid::`), never an expanded occurrence.
 * Before, the search opened every hit by its id alone, so such an occurrence
 * opened without the question, its title said only "Termin bearbeiten", and
 * the line „Anwenden auf: Nur diesen Termin“ was missing.
 */
const shown = vi.hoisted(() => [] as { options: { key: string; run: () => void }[] }[]);
vi.mock('../../mobile/src/api/calendar', () => ({}));
vi.mock('../../mobile/src/state/eventScopeDialog', () => ({
  showEventScopeDialog: (config: { options: { key: string; run: () => void }[] }) => {
    shown.push(config);
  },
}));

/** The phone's module, through a path the type checker does not follow: the
 *  desktop's tsc must not pull the phone's module graph in. */
const SCOPE_MODULE = '../../mobile/src/state/eventEditScope';

interface Params {
  eventId: string | null;
  calendarId: string;
  occurrence?: string | null;
  initialScope?: string;
  initialTitle?: string;
  shownOccurrence?: string;
}
interface ScopeModule {
  editEventWithScope: (
    ev: Record<string, unknown>,
    t: (key: string) => string,
    navigate: (params: Params) => void,
    opts?: { calendar?: Record<string, unknown> | null },
  ) => void;
}
const scope = async () => (await import(/* @vite-ignore */ SCOPE_MODULE)) as ScopeModule;

const t = (key: string) => key;

/** A stored row as the search returns it. */
const row = (id: string, extra: Record<string, unknown> = {}) => ({
  id,
  calendar_id: 'cal-1',
  title: 'Teamrunde',
  start: '2026-07-20T07:00:00.000Z',
  end: '2026-07-20T08:00:00.000Z',
  all_day: false,
  recurrence: null,
  ...extra,
});

const CHANGED = 'ser-1::rid::2026-07-20T07:00:00.000Z';

describe("the phone's search opens a hit as the calendar does (R4)", () => {
  beforeEach(() => {
    shown.length = 0;
  });

  it('asks for the scope where the provider changed one occurrence on its own', async () => {
    const { editEventWithScope } = await scope();
    const navigate = vi.fn();
    editEventWithScope(row(CHANGED), t, navigate);
    expect(navigate).not.toHaveBeenCalled();
    expect(shown).toHaveLength(1);
    expect(shown[0].options.map((option) => option.key)).toEqual(['occurrence', 'thisAndFuture', 'series']);
    // "Nur diesen Termin" opens the changed occurrence itself, by its own id.
    shown[0].options[0].run();
    expect(navigate).toHaveBeenLastCalledWith(
      expect.objectContaining({
        eventId: CHANGED,
        calendarId: 'cal-1',
        occurrence: '2026-07-20T07:00:00.000Z',
        initialScope: 'occurrence',
      }),
    );
    // "Ganze Serie" opens the series.
    shown[0].options[2].run();
    expect(navigate).toHaveBeenLastCalledWith(expect.objectContaining({ eventId: 'ser-1', initialScope: 'series' }));
  });

  it('opens a series and a single directly, as before', async () => {
    const { editEventWithScope } = await scope();
    for (const hit of [row('ser-1', { recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] } }), row('single-1')]) {
      const navigate = vi.fn();
      editEventWithScope(hit, t, navigate);
      expect(navigate).toHaveBeenCalledWith(
        expect.objectContaining({ eventId: hit.id, calendarId: 'cal-1', initialScope: undefined }),
      );
    }
    expect(shown).toHaveLength(0);
  });

  it('hands a birthday hit its name', async () => {
    const { editEventWithScope } = await scope();
    const navigate = vi.fn();
    const id = `${BIRTHDAY_EVENT_PREFIX}contact-1:2026`;
    editEventWithScope(row(id, { title: 'Geburtstag Anna' }), t, navigate);
    expect(navigate).toHaveBeenCalledWith(expect.objectContaining({ eventId: id, initialTitle: 'Geburtstag Anna' }));
  });

  it('opens a changed occurrence in a calendar Aperio cannot write to without a question', async () => {
    const { editEventWithScope } = await scope();
    const navigate = vi.fn();
    editEventWithScope(row(CHANGED), t, navigate, { calendar: { id: 'cal-1', read_only: true } });
    expect(shown).toHaveLength(0);
    expect(navigate).toHaveBeenCalledWith(expect.objectContaining({ eventId: CHANGED, initialScope: 'occurrence' }));
  });

  it("opens someone else's changed meeting without a question, on its own row (77a)", async () => {
    const { editEventWithScope } = await scope();
    const navigate = vi.fn();
    editEventWithScope(row(CHANGED, { organized_elsewhere: true }), t, navigate, {
      calendar: { id: 'cal-1', invitations_reply_only: true },
    });
    expect(shown).toHaveLength(0);
    expect(navigate).toHaveBeenCalledWith(expect.objectContaining({ eventId: CHANGED, initialScope: 'occurrence' }));
  });

  // The screen itself has no runner here: its source must open an event hit
  // through the helper, never by its id alone, and hand over the hit's own
  // calendar, which decides the two cases above.
  it('is the way the search screen opens an event hit', () => {
    const screen = readFileSync(resolve(process.cwd(), 'mobile/src/screens/SearchScreen.tsx'), 'utf8');
    expect(screen).toMatch(/^\s*editEventWithScope\(/m);
    expect(screen).toMatch(/calendar: calendars\.find\(\s*\(c\) => c\.id === ev\.calendar_id,?\s*\)/);
    expect(screen).not.toMatch(/navigate\('EventEditor', \{/);
  });
});
