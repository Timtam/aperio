import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { deviceDefaultZone, deviceZoneFacts, deviceZoneName } from '@aperio/shared';

/**
 * Editing a series as a whole keeps the zone it was written in.
 *
 * The dialog used to rebuild the recurrence from the form as
 * `{rrule, exceptions}`, which dropped `tzid`. Every writer stores what it is
 * handed, so the series came back without its zone — in the local store and on
 * CalDAV, Google, Graph and EWS alike — and slid an hour at the next clock
 * change, in the views, in its reminders and in every other client.
 *
 * An event that becomes a series in the editor keeps the zone each edge has
 * (E6); an edge without one takes the device's zone when the single starts
 * repeating (H2). A series that already recurs without a zone is left as it
 * is: it may be meant to run in UTC.
 *
 * A row of a series opened with the whole-series scope holds that occurrence's
 * fields. It saves onto the series, which it loads: the series keeps its start,
 * its rule and its exceptions unless the edit changed them.
 */

const { invokeMock, onFile, announced, announce } = vi.hoisted(() => {
  /** Everything the dialog hands the screen reader's live region, in order. */
  const announced: string[] = [];
  const announce = (message: string) => {
    announced.push(message);
  };
  /** What `get_event_by_id` answers: the series a row of a series belongs to. */
  const onFile: { series: unknown; updated: unknown } = { series: null, updated: null };
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_event') {
      // What the provider answers: the event as sent, unless a test says otherwise.
      return Promise.resolve(onFile.updated ?? (payload as { event: unknown }).event);
    }
    if (command === 'get_event_by_id') {
      return Promise.resolve(onFile.series);
    }
    // The series' own rows, as the host keeps them: none here.
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    // A string command: the RSVP block asks whose calendar this is.
    if (command === 'calendar_current_user_email' || command === 'get_user_pref') {
      return Promise.resolve(null);
    }
    return Promise.resolve([]);
  });
  return { invokeMock, onFile, announced, announce };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS: Calendar[] = [
  { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'acc-icloud' } as unknown as Calendar,
];

/** A weekly Monday 09:00 series written in Berlin summer time, one Monday excluded. */
const SERIES: CalendarEvent = {
  id: 'ev-series',
  calendar_id: 'cal-work',
  title: 'Teamrunde',
  description: null,
  location: null,
  start: '2026-06-15T07:00:00.000Z',
  end: '2026-06-15T08:00:00.000Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=WEEKLY;BYDAY=MO',
    exceptions: ['2026-06-22T07:00:00.000Z'],
  },
  tzid: 'Europe/Berlin',
  end_tzid: 'Europe/Berlin',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

/** A later Monday of SERIES, as the views expand it. */
const JULY_OCCURRENCE = {
  ...SERIES,
  id: 'ev-series@2026-07-06T07:00:00.000Z',
  series_id: 'ev-series',
  occurrence_start: '2026-07-06T07:00:00.000Z',
  start: '2026-07-06T07:00:00.000Z',
  end: '2026-07-06T08:00:00.000Z',
} as unknown as CalendarEvent;

const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {} };
// One object with one function, like the sibling dialog tests: a fresh
// identity per render would make the editor re-derive its baseline forever.
const REMINDERS = { getDefaultsFor: () => [] };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});
// The rule picker, reduced to the rule it shows and one button: the one-off
// case turns an event into a weekly series without driving the real picker's
// controls. Until it is pressed the form keeps the rule the event was opened
// with.
vi.mock('./RecurrenceSelector', () => ({
  RecurrenceSelector: ({
    value,
    onChange,
  }: {
    value: string | null;
    onChange: (rrule: string | null) => void;
  }) => (
    <>
      <output aria-label="rule shown">{value ?? ''}</output>
      <button type="button" onClick={() => onChange('FREQ=WEEKLY')}>
        weekly
      </button>
      <button type="button" onClick={() => onChange('FREQ=WEEKLY;BYDAY=TU')}>
        tuesdays
      </button>
      <button type="button" onClick={() => onChange(null)}>
        never
      </button>
    </>
  ),
}));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  onFile.series = null;
  onFile.updated = null;
  announced.length = 0;
  vi.restoreAllMocks();
});

/** The `YYYY-MM-DD` day of an instant in Berlin. */
function berlinDay(ms: number): string {
  return new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Europe/Berlin',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(new Date(ms));
}

/** Pretend the device is in Berlin, whatever zone the test machine is in. */
function deviceInBerlin() {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: 'Europe/Berlin',
  });
}

/** Open the event, make the given change, save, and return the event that went out. */
async function saveEditedEvent(
  event: CalendarEvent,
  change?: () => void | Promise<void>,
  initialScope?: 'series',
): Promise<CalendarEvent> {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} initialScope={initialScope} />
    </StrictMode>,
  );
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
  await change?.();
  fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
  await waitFor(() =>
    expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
  );
  const update = invokeMock.mock.calls.find((call) => call[0] === 'update_event');
  return (update?.[1] as { event: CalendarEvent }).event;
}

/** Like {@link saveEditedEvent}, returning the repeat that went out with the
 *  zones it went out with, which are the event's (DESIGN-event-time-zone.md,
 *  T1). */
async function saveEdited(event: CalendarEvent, change?: () => void, initialScope?: 'series') {
  const sent = await saveEditedEvent(event, change, initialScope);
  return sent.recurrence && { ...sent.recurrence, tzid: sent.tzid, end_tzid: sent.end_tzid };
}

describe('EventDialog → editing a series as a whole', () => {
  it('keeps the zone and the exceptions of the series', async () => {
    // A zone other than the device's, so replacing it would show.
    deviceInBerlin();
    const inNewYork = {
      ...SERIES,
      recurrence: { ...SERIES.recurrence },
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    const sent = await saveEdited(inNewYork);
    expect(sent?.tzid).toBe('America/New_York');
    expect(sent?.end_tzid).toBe('America/New_York');
    expect(sent?.exceptions).toEqual(['2026-06-22T07:00:00.000Z']);
    expect(sent?.rrule).toMatch(/FREQ=WEEKLY/);
  });

  it('leaves a series without a zone as it is', async () => {
    // It may be a UTC series (Google's Etc/UTC arrives without a zone); giving
    // it the device's zone would move a late-evening rule to another weekday.
    deviceInBerlin();
    const utc = {
      ...SERIES,
      start: '2026-06-15T23:30:00.000Z',
      end: '2026-06-16T00:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: ['2026-06-22T23:30:00.000Z'] },
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent;
    const sent = await saveEdited(utc);
    expect(sent?.tzid ?? null).toBeNull();
    expect(sent?.exceptions).toEqual(['2026-06-22T23:30:00.000Z']);
  });

  it('keeps the zones of a one-off event that becomes a series (E6)', async () => {
    // Zones of its own, so the device's can be told apart: each edge keeps
    // its zone, and stays on its clock.
    deviceInBerlin();
    const oneOff = {
      ...SERIES,
      recurrence: null,
      tzid: 'America/New_York',
      end_tzid: 'Europe/London',
    } as unknown as CalendarEvent;
    const sent = await saveEdited(oneOff, () => {
      fireEvent.click(screen.getByRole('button', { name: 'weekly' }));
    });
    expect(sent).toEqual({
      rrule: 'FREQ=WEEKLY',
      exceptions: [],
      tzid: 'America/New_York',
      end_tzid: 'Europe/London',
    });
  });

  it('gives an all-day event without zones that becomes a series none', async () => {
    // Fails if the editor hands the core the wrong all-day state: timed, a
    // single without zones that becomes a series takes the device's (H2).
    deviceInBerlin();
    const allDayOneOff = {
      ...SERIES,
      start: '2026-06-14T22:00:00.000Z',
      end: '2026-06-15T22:00:00.000Z',
      all_day: true,
      recurrence: null,
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent;
    const sent = await saveEdited(allDayOneOff, () => {
      fireEvent.click(screen.getByRole('button', { name: 'weekly' }));
    });
    expect(sent).toEqual({ rrule: 'FREQ=WEEKLY', exceptions: [], tzid: null, end_tzid: null });
  });

  it('does not treat an override opened as the whole series as a new series', async () => {
    // A provider override (CalDAV, EWS) carries no rule of its own. Saved as
    // the whole series it lands on the series, which may recur without a zone
    // on purpose, so nothing is stamped, and the series keeps its exceptions.
    deviceInBerlin();
    onFile.series = {
      ...SERIES,
      start: '2026-06-15T23:30:00.000Z',
      end: '2026-06-16T00:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: ['2026-06-29T23:30:00.000Z'] },
      tzid: null,
      end_tzid: null,
    };
    const override = {
      ...SERIES,
      id: 'ev-series::rid::2026-06-22T23:30:00Z',
      start: '2026-06-22T23:30:00.000Z',
      end: '2026-06-23T00:30:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    const sent = await saveEdited(
      override,
      () => {
        fireEvent.click(screen.getByRole('button', { name: 'weekly' }));
      },
      'series',
    );
    expect(sent?.tzid ?? null).toBeNull();
    expect(sent?.end_tzid ?? null).toBeNull();
    expect(sent?.rrule).toBe('FREQ=WEEKLY');
    expect(sent?.exceptions).toEqual(['2026-06-29T23:30:00.000Z']);
  });
});

/**
 * DESIGN-event-time-zone.md, "PR 3 in fünf Schritten", 3a: a save writes back
 * the zones it read, so the change detection, which compares the names as
 * text, sees no change nobody made, and no provider writes UTC over its own
 * zone on the first save.
 */
describe('EventDialog → the zones a stored event keeps', () => {
  /** A one-off flight: leaves Berlin, lands in New York. */
  const FLIGHT = {
    ...SERIES,
    id: 'ev-flight',
    title: 'Flug',
    recurrence: null,
    tzid: 'Europe/Berlin',
    end_tzid: 'America/New_York',
  } as unknown as CalendarEvent;

  it("sends a single event's zones exactly as read", async () => {
    deviceInBerlin();
    const sent = await saveEditedEvent(FLIGHT);
    expect(sent.recurrence).toBeNull();
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('America/New_York');
  });

  it('keeps a UTC name and an alias as spelled', async () => {
    // A row may carry a UTC name (an older reader's, or a copy's, F4);
    // written back as none, it would read as a change.
    deviceInBerlin();
    const sent = await saveEditedEvent({
      ...FLIGHT,
      tzid: 'Etc/UTC',
      end_tzid: 'Asia/Calcutta',
    } as unknown as CalendarEvent);
    expect(sent.tzid).toBe('Etc/UTC');
    expect(sent.end_tzid).toBe('Asia/Calcutta');
  });

  it('sends no zone for a single event made all-day', async () => {
    deviceInBerlin();
    const sent = await saveEditedEvent(FLIGHT, () => {
      fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    });
    expect(sent.all_day).toBe(true);
    expect(sent.tzid ?? null).toBeNull();
    expect(sent.end_tzid ?? null).toBeNull();
  });

  it('keeps the own end zone of an untouched series (E7)', async () => {
    deviceInBerlin();
    const sent = await saveEdited({
      ...SERIES,
      recurrence: { ...SERIES.recurrence },
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    expect(sent?.tzid).toBe('Europe/Berlin');
    expect(sent?.end_tzid).toBe('America/New_York');
  });

  it('keeps the zones of a series whose repeat is switched off (F2)', async () => {
    deviceInBerlin();
    const sent = await saveEditedEvent(
      {
        ...SERIES,
        recurrence: { ...SERIES.recurrence },
        tzid: 'America/New_York',
        end_tzid: 'Europe/London',
      } as unknown as CalendarEvent,
      () => {
        fireEvent.click(screen.getByRole('button', { name: 'never' }));
      },
    );
    expect(sent.recurrence).toBeNull();
    expect(sent.tzid).toBe('America/New_York');
    expect(sent.end_tzid).toBe('Europe/London');
  });
});

describe('EventDialog → a row of a series saved as the whole series', () => {
  it('keeps the series start when the dates are untouched', async () => {
    // The form holds the July occurrence; writing it as it is moved the series
    // start to July and the June Mondays disappeared.
    deviceInBerlin();
    onFile.series = SERIES;
    const sent = await saveEditedEvent(JULY_OCCURRENCE, undefined, 'series');
    expect(sent.id).toBe('ev-series');
    expect(sent.start).toBe(SERIES.start);
    expect(sent.end).toBe(SERIES.end);
    expect(sent.recurrence).toEqual(SERIES.recurrence);
    expect(sent.tzid ?? null).toBe(SERIES.tzid ?? null);
  });

  it("keeps the series' own end zone when nothing is changed (E7)", async () => {
    // The row opened is the occurrence; the series written is the one
    // loaded, with the end zone it stores.
    deviceInBerlin();
    onFile.series = { ...SERIES, end_tzid: 'America/New_York' } as CalendarEvent;
    const sent = await saveEditedEvent(JULY_OCCURRENCE, undefined, 'series');
    expect(sent.id).toBe('ev-series');
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('America/New_York');
  });

  it('gives the whole series a new time and takes its exceptions along', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    const sent = await saveEditedEvent(
      JULY_OCCURRENCE,
      () => {
        fireEvent.change(screen.getByLabelText(/startzeit|start time/i), {
          target: { value: '10:30' },
        });
      },
      'series',
    );
    // The series' own day, at the new time on its clock: 10:30 in Berlin,
    // whatever clock this machine runs on (stage 12).
    expect(sent.start).toBe('2026-06-15T08:30:00.000Z');
    // The excluded Monday moved with it, or it would come back at 10:30.
    const moved = Date.parse(sent.start) - Date.parse(SERIES.start);
    expect(moved).not.toBe(0);
    expect(sent.recurrence?.exceptions).toEqual([
      new Date(Date.parse(SERIES.recurrence!.exceptions[0]) + moved).toISOString(),
    ]);
  });

  it('keeps the series rule when an override is saved unchanged', async () => {
    // An override carries no rule, and the form had none to send: the series
    // lost its rule.
    deviceInBerlin();
    onFile.series = SERIES;
    const override = {
      ...SERIES,
      id: 'ev-series::rid::2026-07-06T07:00:00Z',
      start: '2026-07-06T07:30:00.000Z',
      end: '2026-07-06T08:30:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    const sent = await saveEditedEvent(override, undefined, 'series');
    expect(sent.recurrence).toEqual(SERIES.recurrence);
    expect(sent.tzid ?? null).toBe(SERIES.tzid ?? null);
    expect(sent.start).toBe(SERIES.start);
  });
});

describe('EventDialog → one changed occurrence saved in place', () => {
  it('says the colour with the save, which the core keeps on the device', async () => {
    // Exchange may detach it as a single with an id of its own, so only the core
    // knows which event wears the colour.
    deviceInBerlin();
    const override = {
      ...SERIES,
      id: 'ev-series::rid::2026-07-06T07:00:00Z',
      start: '2026-07-06T07:30:00.000Z',
      end: '2026-07-06T08:30:00.000Z',
      recurrence: null,
      color_label: 'red',
    } as unknown as CalendarEvent;
    onFile.updated = { ...override, id: 'S:NEW-ID|NCK' };
    const onClose = vi.fn();
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={onClose} event={override} initialScope="occurrence" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());

    const calls = (command: string) =>
      invokeMock.mock.calls.filter((call) => call[0] === command).map((call) => call[1]);
    expect(calls('update_event')).toMatchObject([
      { event: { id: override.id, color_label: 'red' }, before: { color_label: 'red' } },
    ]);
    expect(calls('set_event_color')).toEqual([]);
  });

  it('says that the occurrence is still in its series where Exchange detached it and kept it', async () => {
    deviceInBerlin();
    const override = {
      ...SERIES,
      id: 'ev-series::rid::2026-07-06T07:00:00Z',
      start: '2026-07-06T07:30:00.000Z',
      end: '2026-07-06T08:30:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    onFile.updated = {
      ...override,
      id: 'S:NEW-ID|NCK',
      original_left_in: { container: override.calendar_id, deletion: 'waits' },
    };
    const onClose = vi.fn();
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={onClose} event={override} initialScope="occurrence" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    // Said before the editor goes, and the save is through: there is nothing to save again.
    expect(await screen.findByText(/als eigener Termin gespeichert/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: /speichern|save/i })).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe('EventDialog → an occurrence keeps the zones it stood on (T9, E6)', () => {
  /** The July Monday of a series that ends in another zone of its own. */
  const occurrenceOfFlightSeries = {
    ...JULY_OCCURRENCE,
    end_tzid: 'America/New_York',
  } as unknown as CalendarEvent;
  /** The calendar keeps a changed occurrence inside its series (79b). */
  const holdingExceptions = () => {
    const calendar = CALENDARS[0] as { stores_occurrence_exceptions?: boolean };
    calendar.stores_occurrence_exceptions = true;
    return () => {
      delete calendar.stores_occurrence_exceptions;
    };
  };

  /** Open `event` for only this occurrence, change the title, save, and
   *  return what `command` sent. */
  async function saveOccurrence(
    event: CalendarEvent,
    command: 'update_event' | 'detach_occurrence',
    change?: () => void,
  ): Promise<CalendarEvent> {
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={event} initialScope="occurrence" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    fireEvent.change(screen.getByRole('combobox', { name: /titel|title/i }), {
      target: { value: 'Teamrunde, verlegt' },
    });
    change?.();
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === command)).toBe(true),
    );
    const call = invokeMock.mock.calls.find((c) => c[0] === command)?.[1] as {
      event?: CalendarEvent;
      detach?: { event: CalendarEvent };
    };
    return (call.event ?? call.detach?.event) as CalendarEvent;
  }

  it("writes an expanded occurrence in place with its series' zones", async () => {
    deviceInBerlin();
    const restore = holdingExceptions();
    try {
      const sent = await saveOccurrence(occurrenceOfFlightSeries, 'update_event');
      // The occurrence the save creates, addressed by its slot.
      expect(sent.id).toBe('ev-series::rid::2026-07-06T07:00:00Z');
      expect(sent.recurrence).toBeNull();
      expect(sent.tzid).toBe('Europe/Berlin');
      expect(sent.end_tzid).toBe('America/New_York');
    } finally {
      restore();
    }
  });

  /** A changed occurrence the provider holds, at 07:30 instead of 07:00. */
  const exception = {
    ...SERIES,
    id: 'ev-series::rid::2026-07-06T07:00:00Z',
    start: '2026-07-06T07:30:00.000Z',
    end: '2026-07-06T08:30:00.000Z',
    recurrence: null,
    tzid: 'Asia/Calcutta',
    end_tzid: null,
  } as unknown as CalendarEvent;

  it('writes an exception in place with its own zones, as read', async () => {
    deviceInBerlin();
    const own = await saveOccurrence(exception, 'update_event');
    expect(own.id).toBe(exception.id);
    expect(own.tzid).toBe('Asia/Calcutta');
    expect(own.end_tzid).toBeNull();
  });

  it("gives an exception read without zones none, not its series'", async () => {
    // A row read before its provider carried an occurrence's zones (F1). The
    // series stands on zones neither null nor the device's, so a save that
    // fell back to them would show.
    deviceInBerlin();
    onFile.series = { ...SERIES, tzid: 'America/Chicago', end_tzid: 'America/Chicago' };
    const bare = await saveOccurrence(
      { ...exception, tzid: null, end_tzid: null } as unknown as CalendarEvent,
      'update_event',
    );
    expect(bare.tzid).toBeNull();
    expect(bare.end_tzid).toBeNull();
  });

  it("carves an occurrence out as a single that keeps its series' zones (E6)", async () => {
    // The calendar keeps no exceptions: the occurrence leaves its series.
    deviceInBerlin();
    const created = await saveOccurrence(occurrenceOfFlightSeries, 'detach_occurrence');
    expect(created.recurrence).toBeNull();
    expect(created.start).toBe(occurrenceOfFlightSeries.start);
    expect(created.tzid).toBe('Europe/Berlin');
    expect(created.end_tzid).toBe('America/New_York');
  });

  it('carves an occurrence made all-day out without a zone', async () => {
    deviceInBerlin();
    const created = await saveOccurrence(occurrenceOfFlightSeries, 'detach_occurrence', () => {
      fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    });
    expect(created.all_day).toBe(true);
    expect(created.tzid).toBeNull();
    expect(created.end_tzid).toBeNull();
  });

  it('writes an occurrence made all-day in place without a zone', async () => {
    deviceInBerlin();
    const restore = holdingExceptions();
    try {
      const sent = await saveOccurrence(occurrenceOfFlightSeries, 'update_event', () => {
        fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
      });
      expect(sent.all_day).toBe(true);
      // Strict: the row the save starts from carries the series' zones.
      expect(sent.tzid).toBeNull();
      expect(sent.end_tzid).toBeNull();
    } finally {
      restore();
    }
  });

  /** An all-day occurrence whose row carries zones all the same. */
  const allDayOccurrence = {
    ...occurrenceOfFlightSeries,
    all_day: true,
    start: new Date(2026, 6, 6).toISOString(),
    end: new Date(2026, 6, 7).toISOString(),
  } as unknown as CalendarEvent;
  const givenATime = () => {
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    fireEvent.change(screen.getByLabelText(/startzeit|start time/i), {
      target: { value: '09:00' },
    });
  };

  it('gives an occurrence opened all-day and saved with a time no zone, in place', async () => {
    // It stands on the device's clock, as a single given a time does.
    deviceInBerlin();
    const restore = holdingExceptions();
    try {
      const sent = await saveOccurrence(allDayOccurrence, 'update_event', givenATime);
      expect(sent.all_day).toBe(false);
      expect(sent.tzid).toBeNull();
      expect(sent.end_tzid).toBeNull();
    } finally {
      restore();
    }
  });

  it('gives an occurrence opened all-day and saved with a time no zone, carved out', async () => {
    deviceInBerlin();
    const created = await saveOccurrence(allDayOccurrence, 'detach_occurrence', givenATime);
    expect(created.all_day).toBe(false);
    expect(created.tzid).toBeNull();
    expect(created.end_tzid).toBeNull();
  });
});

describe('EventDialog → the scope chosen up front', () => {
  it('is named by the title and by a read-only field Tab reaches', async () => {
    // The title is read out when the dialog opens. The line in the form was
    // a paragraph, which Tab never reached.
    deviceInBerlin();
    onFile.series = SERIES;
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={JULY_OCCURRENCE} initialScope="occurrence" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    expect(
      screen.getByRole('dialog', { name: /^(nur diesen termin bearbeiten|edit this occurrence only)$/i }),
    ).toBeTruthy();
    const field = screen.getByRole('textbox', { name: /^(anwenden auf|apply to)$/i }) as HTMLInputElement;
    expect(field.readOnly).toBe(true);
    expect(field.value).toMatch(/^(nur diesen termin|this occurrence only)$/i);
    expect(field.tabIndex).toBe(0);
  });

  it('names the whole series, which opens the series itself', async () => {
    deviceInBerlin();
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={SERIES} initialScope="series" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    expect(
      screen.getByRole('dialog', { name: /^(ganze serie bearbeiten|edit the whole series)$/i }),
    ).toBeTruthy();
    const field = screen.getByRole('textbox', { name: /^(anwenden auf|apply to)$/i }) as HTMLInputElement;
    expect(field.readOnly).toBe(true);
    expect(field.value).toMatch(/^(ganze serie|whole series)$/i);
  });

  it('keeps the plain title for an event that is no occurrence', async () => {
    deviceInBerlin();
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={SERIES} />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    expect(screen.getByRole('dialog', { name: /^(termin bearbeiten|edit event)$/i })).toBeTruthy();
    expect(screen.queryByRole('textbox', { name: /^(anwenden auf|apply to)$/i })).toBeNull();
  });
});

describe('EventDialog → who may notify the attendees', () => {
  // Only the organizer notifies anyone (decision 70a).
  const meeting = (organizedElsewhere: boolean) =>
    ({
      ...SERIES,
      recurrence: null,
      attendees: ['bob@example.com'],
      organizer: 'boss@example.com',
      organized_elsewhere: organizedElsewhere,
    }) as unknown as CalendarEvent;
  const notifyToggle = () =>
    screen.queryByRole('checkbox', { name: /teilnehmer benachrichtigen|notify attendees/i });

  async function open(event: CalendarEvent) {
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={event} />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
  }

  it('offers the notify toggle for a meeting the account organizes', async () => {
    deviceInBerlin();
    const cal = CALENDARS[0] as { supports_scheduling?: boolean };
    cal.supports_scheduling = true;
    try {
      await open(meeting(false));
      expect(notifyToggle()).not.toBeNull();
    } finally {
      delete cal.supports_scheduling;
    }
  });

  it('offers no notify toggle for a meeting someone else organizes', async () => {
    deviceInBerlin();
    const cal = CALENDARS[0] as { supports_scheduling?: boolean };
    cal.supports_scheduling = true;
    try {
      await open(meeting(true));
      expect(notifyToggle()).toBeNull();
      fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
      await waitFor(() =>
        expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
      );
      const update = invokeMock.mock.calls.filter((call) => call[0] === 'update_event').pop();
      expect((update?.[1] as { event: CalendarEvent }).event.send_invitations).toBe(false);
    } finally {
      delete cal.supports_scheduling;
    }
  });

  /** A calendar whose provider mails the attendees about every change and
   *  about a deletion (iCloud; decisions 76a, 80a). */
  function alwaysNotifying(): () => void {
    const cal = CALENDARS[0] as {
      supports_scheduling?: boolean;
      always_notifies_attendees?: boolean;
      notifier_name?: string;
    };
    cal.supports_scheduling = true;
    cal.always_notifies_attendees = true;
    cal.notifier_name = 'iCloud';
    return () => {
      delete cal.supports_scheduling;
      delete cal.always_notifies_attendees;
      delete cal.notifier_name;
    };
  }
  const alwaysSentence = /iCloud informiert die Teilnehmer über jede Änderung|iCloud informs the attendees of every change/i;

  it('says who informs the attendees instead of offering a choice iCloud would not keep', async () => {
    deviceInBerlin();
    const restore = alwaysNotifying();
    try {
      await open(meeting(false));
      expect(notifyToggle()).toBeNull();
      const note = screen.getByText(alwaysSentence);
      // Tab reaches it, and it is read by its text.
      expect(note.getAttribute('tabindex')).toBe('0');
      expect(note.getAttribute('aria-label')).toMatch(alwaysSentence);
      fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
      await waitFor(() =>
        expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
      );
      const update = invokeMock.mock.calls.filter((call) => call[0] === 'update_event').pop();
      expect((update?.[1] as { event: CalendarEvent }).event.send_invitations).toBe(true);
    } finally {
      restore();
    }
  });

  /**
   * Decision 98, from live round 6: the calendar says iCloud informs the
   * attendees; this event's own resource says the server may not send for it
   * (RFC 6638 `SCHEDULE-AGENT`). The event wins, and the editor says nobody
   * will hear of the change instead of promising a mail.
   */
  it('says nobody is told where the event keeps the server out (98)', async () => {
    deviceInBerlin();
    const restore = alwaysNotifying();
    try {
      await open({ ...meeting(false), scheduling_silenced: true } as CalendarEvent);
      // Still no switch: asking to notify would ask for what will not happen.
      expect(notifyToggle()).toBeNull();
      expect(screen.queryByText(alwaysSentence)).toBeNull();
      const silent = /nicht über iCloud verschickt|not sent through iCloud/i;
      const note = screen.getByText(silent);
      // The same tab stop as the sentence it replaces, read by its own text.
      expect(note.getAttribute('tabindex')).toBe('0');
      expect(note.getAttribute('aria-label')).toMatch(silent);
    } finally {
      restore();
    }
  });

  it('deletes such a meeting after a confirmation that says so, without a silent choice', async () => {
    deviceInBerlin();
    const restore = alwaysNotifying();
    try {
      await open(meeting(false));
      fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete)$/i }));
      await screen.findByText(/iCloud informiert die Teilnehmer über die Absage|iCloud informs the attendees of the cancellation/i);
      expect(
        screen.queryByRole('button', { name: /ohne benachrichtigung entfernen|remove without notifying/i }),
      ).toBeNull();
      fireEvent.click(
        screen.getByRole('button', { name: /absagen & teilnehmer benachrichtigen|cancel & notify attendees/i }),
      );
      await waitFor(() =>
        expect(invokeMock.mock.calls.some((call) => call[0] === 'delete_event')).toBe(true),
      );
      const del = invokeMock.mock.calls.filter((call) => call[0] === 'delete_event').pop();
      expect((del?.[1] as { send_cancellations: boolean | null }).send_cancellations).toBe(true);
    } finally {
      restore();
    }
  });

  /**
   * Decision 98: nobody is told, so nothing is CANCELLED for anyone — but the
   * delete still asks, and says so. Before this, a silenced meeting fell
   * through every branch and was deleted on one click, with no dialog and
   * without the sentence ever being read.
   */
  it('asks before deleting a silenced meeting, and sends nothing (98)', async () => {
    deviceInBerlin();
    const restore = alwaysNotifying();
    try {
      await open({ ...meeting(false), scheduling_silenced: true } as CalendarEvent);
      fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete)$/i }));
      // The dialog is there, and it says what will not happen.
      const sentence = await screen.findByText(
        /Die Teilnehmer erfahren von der Absage nichts|attendees are not told about the cancellation/i,
      );
      // The editor has a Delete button of its own; this is the dialog's.
      const dialog = within(sentence.closest('[role="dialog"]') as HTMLElement);
      // Not a cancellation: no "cancel & notify", no "remove without notifying".
      expect(
        dialog.queryByRole('button', {
          name: /absagen & teilnehmer benachrichtigen|cancel & notify attendees/i,
        }),
      ).toBeNull();
      expect(
        dialog.queryByRole('button', {
          name: /ohne benachrichtigung entfernen|remove without notifying/i,
        }),
      ).toBeNull();
      // Nothing was deleted by opening the dialog.
      expect(invokeMock.mock.calls.some((call) => call[0] === 'delete_event')).toBe(false);
      fireEvent.click(
        dialog.getByRole('button', { name: /^(löschen|delete|bestätigen|confirm)$/i }),
      );
      await waitFor(() =>
        expect(invokeMock.mock.calls.some((call) => call[0] === 'delete_event')).toBe(true),
      );
      const del = invokeMock.mock.calls.filter((call) => call[0] === 'delete_event').pop();
      expect((del?.[1] as { send_cancellations: boolean | null }).send_cancellations).toBe(false);
    } finally {
      restore();
    }
  });

  it('asks about someone else\'s meeting not at all on delete (70a)', async () => {
    deviceInBerlin();
    const restore = alwaysNotifying();
    try {
      await open(meeting(true));
      fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete)$/i }));
      await waitFor(() =>
        expect(invokeMock.mock.calls.some((call) => call[0] === 'delete_event')).toBe(true),
      );
      expect(
        screen.queryByRole('button', { name: /absagen & teilnehmer benachrichtigen|cancel & notify attendees/i }),
      ).toBeNull();
    } finally {
      restore();
    }
  });

  // The sentence is said once, as part of what the user just did: with
  // "X added", so neither announcement cuts the other off, or after another
  // calendar is chosen. On open it is simply there.
  it('says the sentence with the first guest added, in the same announcement', async () => {
    deviceInBerlin();
    const restore = alwaysNotifying();
    try {
      await open({ ...SERIES, recurrence: null } as unknown as CalendarEvent);
      expect(announced.some((m) => alwaysSentence.test(m))).toBe(false);
      const input = document.querySelector<HTMLInputElement>('.attendee-picker__input')!;
      fireEvent.change(input, { target: { value: 'bob@example.com' } });
      fireEvent.keyDown(input, { key: 'Enter' });
      await screen.findByText(alwaysSentence);
      const said = announced.filter((m) => alwaysSentence.test(m));
      expect(said).toHaveLength(1);
      expect(said[0]).toMatch(/^bob@example\.com (hinzugefügt|added)\. /i);
      // A second guest changes nothing about who informs them.
      fireEvent.change(input, { target: { value: 'carol@example.com' } });
      fireEvent.keyDown(input, { key: 'Enter' });
      await screen.findByText('carol@example.com');
      expect(announced.filter((m) => alwaysSentence.test(m))).toHaveLength(1);
    } finally {
      restore();
    }
  });

  it('says nothing on open, and the sentence when a calendar that mails is chosen', async () => {
    deviceInBerlin();
    const icloud = {
      id: 'cal-icloud',
      name: 'iCloud',
      read_only: false,
      account_id: 'acc-icloud',
      supports_scheduling: true,
      always_notifies_attendees: true,
      notifier_name: 'iCloud',
    } as unknown as Calendar;
    CALENDARS.push(icloud);
    STORE.selectedCalendarIds.add('cal-icloud');
    try {
      await open(meeting(false));
      expect(announced.some((m) => alwaysSentence.test(m))).toBe(false);
      fireEvent.change(screen.getByRole('combobox', { name: /kalender|calendar/i }), {
        target: { value: 'cal-icloud' },
      });
      await screen.findByText(alwaysSentence);
      expect(announced.filter((m) => alwaysSentence.test(m))).toHaveLength(1);
    } finally {
      CALENDARS.pop();
      STORE.selectedCalendarIds.delete('cal-icloud');
    }
  });

  it('keeps the notify toggle when the last attendee is removed', async () => {
    // The one removed may still get a cancellation (decision 74a).
    deviceInBerlin();
    const cal = CALENDARS[0] as { supports_scheduling?: boolean };
    cal.supports_scheduling = true;
    try {
      await open(meeting(false));
      fireEvent.click(screen.getByRole('button', { name: /bob@example\.com.*(entfernen|remove)/i }));
      await waitFor(() => expect(screen.queryByRole('button', { name: /bob@example\.com/i })).toBeNull());
      expect(notifyToggle()).not.toBeNull();
      fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
      await waitFor(() =>
        expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
      );
      const update = invokeMock.mock.calls.filter((call) => call[0] === 'update_event').pop();
      const sent = (update?.[1] as { event: CalendarEvent }).event;
      expect(sent.attendees).toEqual([]);
      expect(sent.send_invitations).toBe(true);
    } finally {
      delete cal.supports_scheduling;
    }
  });
});

describe('EventDialog → the whole series moves as from its first occurrence (191, 195, 198, 199)', () => {
  const setStartDate = (value: string) =>
    fireEvent.change(screen.getByLabelText(/^beginnt am$|^start date$|^startdatum$/i), {
      target: { value },
    });
  const ruleShown = () => screen.getByRole('status', { name: 'rule shown' }).textContent;
  /** The day the form shows for an instant, `days` on: a series' fields
   *  stand on its clock, Berlin here, whatever clock this machine runs on. */
  const dayOn = (iso: string, days = 0) => berlinDay(Date.parse(iso) + days * 86_400_000);

  it('moves "every Monday" to Tuesday with a later occurrence, and its deletion by place', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    const sent = await saveEditedEvent(
      JULY_OCCURRENCE,
      () => {
        setStartDate(dayOn(JULY_OCCURRENCE.start, 1));
        // In the field before anything is saved (199).
        expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=TU');
      },
      'series',
    );
    // The series' own start, a day on; the deleted 22 June is the deleted 23rd.
    expect(sent.start).toBe('2026-06-16T07:00:00.000Z');
    expect(sent.recurrence).toEqual({
      rrule: 'FREQ=WEEKLY;BYDAY=TU',
      exceptions: ['2026-06-23T07:00:00.000Z'],
    });
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('Europe/Berlin');
  });

  it('moves the series opened as itself', async () => {
    deviceInBerlin();
    const sent = await saveEditedEvent(SERIES, () => {
      setStartDate(dayOn(SERIES.start, 1));
      expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=TU');
    });
    expect(sent.start).toBe('2026-06-16T07:00:00.000Z');
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(sent.recurrence?.exceptions).toEqual(['2026-06-23T07:00:00.000Z']);
  });

  it('keeps an evening deletion on its day when the whole series becomes all-day (191)', async () => {
    // 18:00 sat closer to the next day's midnight than to its own, so the
    // switch deleted the Tuesday instead. All on this machine's clock — the
    // series in its zone, the field and the device's days alike — and the
    // zone goes with the time of day.
    const machineZone = new Intl.DateTimeFormat().resolvedOptions().timeZone;
    const evening = {
      ...SERIES,
      start: new Date(2026, 5, 15, 18).toISOString(),
      end: new Date(2026, 5, 15, 19).toISOString(),
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: [new Date(2026, 5, 22, 18).toISOString()],
      },
      tzid: machineZone,
    } as unknown as CalendarEvent;
    const sent = await saveEditedEvent(evening, () => {
      fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    });
    expect(sent.all_day).toBe(true);
    expect(sent.recurrence?.exceptions).toEqual([new Date(2026, 5, 22).toISOString()]);
    expect(sent.tzid ?? null).toBeNull();
  });

  it("gives an all-day series that gets a time of day the device's zone, its deletion at that time", async () => {
    // On this machine's clock and days: the device is the machine.
    const days = {
      ...SERIES,
      start: new Date(2026, 5, 15).toISOString(),
      end: new Date(2026, 5, 16).toISOString(),
      all_day: true,
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: [new Date(2026, 5, 22).toISOString()],
      },
      tzid: null,
    } as unknown as CalendarEvent;
    const sent = await saveEditedEvent(days, () => {
      fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
      fireEvent.change(screen.getByLabelText(/startzeit|start time/i), {
        target: { value: '09:00' },
      });
    });
    expect(sent.all_day).toBe(false);
    // The zone a created series gets, the core's default for this device (E1):
    // this pins that the save asks for it; its spelling (117a) is pinned in
    // seriesSplit.test.ts and the core.
    expect(sent.tzid ?? null).toBe(deviceDefaultZone(null, deviceZoneFacts(deviceZoneName(), [])).zone);
    expect(sent.recurrence?.exceptions).toEqual([new Date(Date.parse(sent.start) + 7 * 86_400_000).toISOString()]);
  });

  it('writes the rule the field shows when one set at another date is put back', async () => {
    // Moved to Tuesday, "Tuesdays" set there, the date back on Monday: the
    // field says Mondays, and Mondays are written, not the Tuesdays.
    deviceInBerlin();
    const sent = await saveEditedEvent(SERIES, () => {
      setStartDate(dayOn(SERIES.start, 1));
      fireEvent.click(screen.getByRole('button', { name: 'tuesdays' }));
      setStartDate(dayOn(SERIES.start));
      expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=MO');
    });
    expect(sent.start).toBe(SERIES.start);
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
    expect(sent.recurrence?.exceptions).toEqual(['2026-06-22T07:00:00.000Z']);
  });

  it('keeps a deleted first occurrence deleted when the whole series gets a new time', async () => {
    // Nobody is saving the first Monday: it stays deleted at the new time.
    deviceInBerlin();
    const firstDeleted = {
      ...SERIES,
      recurrence: { ...SERIES.recurrence, exceptions: [SERIES.start] },
    } as unknown as CalendarEvent;
    const sent = await saveEditedEvent(firstDeleted, () => {
      fireEvent.change(screen.getByLabelText(/startzeit|start time/i), {
        target: { value: '10:30' },
      });
    });
    expect(sent.start).not.toBe(SERIES.start);
    expect(sent.recurrence?.exceptions).toEqual([sent.start]);
  });

  it('shows the end a whole series opened at a later occurrence will be written with', async () => {
    // Monthly from 31 January until 31 December, seven times: moved a day on
    // from its 31 March, the series starts on 1 February and keeps seven,
    // so it ends on 1 August — read from the series' own start, in the field
    // as on saving.
    deviceInBerlin();
    const monthly = {
      ...SERIES,
      start: '2026-01-31T08:00:00.000Z',
      end: '2026-01-31T09:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=MONTHLY;UNTIL=20261231T080000Z',
        exceptions: [],
      },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent;
    onFile.series = monthly;
    const march = {
      ...monthly,
      id: 'ev-series@2026-03-31T07:00:00.000Z',
      series_id: 'ev-series',
      occurrence_start: '2026-03-31T07:00:00.000Z',
      start: '2026-03-31T07:00:00.000Z',
      end: '2026-03-31T08:00:00.000Z',
    } as unknown as CalendarEvent;
    const sent = await saveEditedEvent(
      march,
      async () => {
        setStartDate(dayOn('2026-03-31T07:00:00.000Z', 1));
        await waitFor(() => expect(ruleShown()).toBe('FREQ=MONTHLY;UNTIL=20260801T070000Z'));
      },
      'series',
    );
    expect(sent.start).toBe('2026-02-01T08:00:00.000Z');
    expect(sent.recurrence?.rrule).toBe('FREQ=MONTHLY;UNTIL=20260801T070000Z');
  });

  it('says a whole series that cannot move with its date, and writes nothing (193)', async () => {
    deviceInBerlin();
    const firstMonday = {
      ...SERIES,
      start: '2026-06-01T07:00:00.000Z',
      end: '2026-06-01T08:00:00.000Z',
      recurrence: { rrule: 'FREQ=MONTHLY;BYDAY=1MO', exceptions: [] },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent;
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={firstMonday} />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    setStartDate(dayOn(firstMonday.start, 1));
    expect(ruleShown()).toBe('FREQ=MONTHLY;BYDAY=1MO');
    // Focusable, and without "only this occurrence": the series itself is open.
    const hint = screen.getByText(
      /^Die Wiederholung kann nicht mit dem neuen Datum oder der neuen Uhrzeit wandern: .*Wähle sie selbst neu\.$|^The repeat cannot move with the new date or time: .*Choose it yourself\.$/,
    );
    expect(hint.getAttribute('tabindex')).toBe('0');
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    expect(
      await screen.findByText(/als ganze Serie nicht auf das neue Datum|as a whole series/),
    ).toBeTruthy();
    expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(false);
  });
});
