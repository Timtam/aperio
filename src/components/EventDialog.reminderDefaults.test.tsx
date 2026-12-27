import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { DefaultReminder } from '@aperio/shared';
import type { Calendar, CalendarEvent } from '../api/types';
import { splitAsked, splitDone } from '../testing/seriesSplit';

/**
 * Which of a calendar's default reminders may appear as an editable row.
 *
 * Only an ATTACHED default stands in for the event's own reminders — the core
 * drops it as soon as the event carries any. An entry that stays "only in
 * Aperio" fires ON TOP of whatever the event carries, so offering it as a row
 * would lie to the user: changing 15 to 30 would not move that reminder, it
 * would add a second one and leave the first ringing, with nothing on screen
 * or in the screen reader to show it.
 */

/** Rows the host would return for `list_event_local_reminders`. Swapped per
 *  test; everything else answers with an empty list, as before. */
const privateRows = vi.hoisted(() => ({ current: [] as unknown[] }));
/** What the host would return for `update_event` — a real event shape, since
 *  the dialog keys the private row by what came BACK from the save. */
const savedEvent = vi.hoisted(() => ({ current: null as unknown }));
/** What the host would return for `get_event_by_id` — the series master a
 *  split reads its rule from. */
const seriesMaster = vi.hoisted(() => ({ current: null as unknown }));
/** Set to make `create_event` fail, as an offline account would. */
const createFails = vi.hoisted(() => ({ current: false }));
/** Why the occurrence a detached event stood for is still there, if it is. */
const slotKept = vi.hoisted(() => ({ current: null as string | null }));
const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, payload?: unknown) => {
    void payload;
    if (command === 'list_event_local_reminders') return Promise.resolve(privateRows.current);
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    if (command === 'get_whole_series') {
      return Promise.resolve({ series: seriesMaster.current, rows: [] });
    }
    if (command === 'get_event_by_id' && seriesMaster.current) {
      return Promise.resolve(seriesMaster.current);
    }
    if (command === 'update_event' && savedEvent.current) {
      return Promise.resolve(savedEvent.current);
    }
    if (command === 'detach_occurrence') {
      if (createFails.current) return Promise.reject(new Error('offline'));
      const { detach } = payload as { detach: { calendar_id: string; event: object } };
      const left = { container: detach.calendar_id, deletion: slotKept.current };
      const original_left_in = slotKept.current ? left : null;
      return Promise.resolve({ ...EVENT, ...detach.event, id: 'created-1', original_left_in });
    }
    if (command === 'create_event') {
      if (createFails.current) return Promise.reject(new Error('offline'));
      const request = (payload as { request: { calendar_id: string } }).request;
      return Promise.resolve({ ...EVENT, id: 'created-1', calendar_id: request.calendar_id });
    }
    if (command === 'split_series') return Promise.resolve(splitDone(payload, 'created-1'));
    return Promise.resolve([]);
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

// An EXTERNAL calendar: the placement choice only exists where there is
// somebody else to tell. The local case is asserted on its own below.
const CALENDARS: Calendar[] = [
  {
    id: 'cal-work',
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-icloud',
  } as unknown as Calendar,
  {
    id: 'cal-home',
    name: 'Privat',
    read_only: false,
    account_id: 'acc-icloud',
  } as unknown as Calendar,
];

/** An iCloud-shaped event: no VALARM of its own. */
const EVENT: CalendarEvent = {
  id: 'ev-1',
  calendar_id: 'cal-work',
  title: 'Zahnarzt',
  description: null,
  location: null,
  start: '2026-06-15T09:00:00.000Z',
  end: '2026-06-15T10:00:00.000Z',
  all_day: false,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

const ATTACHED: DefaultReminder = {
  kind: { type: 'relative', minutes_before: 60 },
  sound: null,
  attach: true,
};
const IN_APERIO: DefaultReminder = {
  kind: { type: 'relative', minutes_before: 1440 },
  sound: null,
};

const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work', 'cal-home']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {} };
/** Swapped per test before mounting. */
let defaults: DefaultReminder[] = [];

vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => STORE,
}));
vi.mock('../state/viewStateContext', () => ({
  useViewState: () => VIEW_STATE,
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => DIALOG_STATE,
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
// ONE object with ONE function, like the sibling prefill test. A fresh
// identity per render would make the dialog re-derive its baseline on every
// render — the editor is built to adopt a fresh baseline while the form is
// pristine, so a churning mock turns that into an endless loop and the test
// spins instead of failing. The mutable `defaults` behind it is what each test
// swaps.
const REMINDERS = { getDefaultsFor: () => defaults };
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<
    typeof import('../state/useTitleSuggestions')
  >('../state/useTitleSuggestions');
  return { ...actual, useTitleSuggestions: () => [] };
});

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  defaults = [];
  privateRows.current = [];
  savedEvent.current = null;
  seriesMaster.current = null;
  createFails.current = false;
  slotKept.current = null;
  (CALENDARS[0] as { stores_occurrence_exceptions?: boolean }).stores_occurrence_exceptions =
    undefined;
});

async function openEditor(
  calendarDefaults: DefaultReminder[],
  {
    event = EVENT,
    initialScope,
  }: { event?: CalendarEvent; initialScope?: 'occurrence' | 'this_and_future' | 'series' } = {},
) {
  defaults = calendarDefaults;
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} initialScope={initialScope} />
    </StrictMode>,
  );
  // The dialog is up once its calendar picker is. The generous window is for
  // the full suite: this renders a whole editor, and under parallel load the
  // 1s default expires while the machine is still busy elsewhere.
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
}

const reminderRows = () => screen.queryAllByRole('group', { name: /Erinnerung \d/i });

describe('EventDialog → the calendar defaults it shows', () => {
  it('shows an attached default as the event\'s own reminder row', async () => {
    await openEditor([ATTACHED]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
  });

  it('never shows an "only in Aperio" default as a row', async () => {
    // It fires on top of the event's own reminders and cannot be edited from
    // here — the settings page owns it.
    await openEditor([IN_APERIO]);
    await waitFor(() =>
      expect(screen.getByRole('combobox', { name: /kalender/i })).toBeInTheDocument(),
    );
    expect(reminderRows()).toHaveLength(0);
  });

  it('shows only the attached half of a mixed list', async () => {
    await openEditor([IN_APERIO, ATTACHED]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
  });
  it('lets an untouched default follow the all-day switch', async () => {
    // A timed appointment with no reminders shows the default as it is; made
    // all-day, the planner rings the default as whole days, and the row says so.
    await openEditor([ATTACHED]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
    fireEvent.click(screen.getByRole('checkbox', { name: /Ganztägig|All day/i }));
    await waitFor(() => {
      const kind = within(reminderRows()[0]).getByRole('combobox', { name: /Typ|Type/ });
      expect((kind as HTMLSelectElement).value).toBe('on_day');
    });
  });

  it('shows a default on an all-day appointment as the planner rings it', async () => {
    // "1 hour before" as the calendar's default rings on the day itself at
    // the day-start time (TODO B7 222). As the appointment's own row it would
    // read exactly, 23:00 the evening before — so the row shows it rounded,
    // and touching it saves what it shows.
    await openEditor([ATTACHED], { event: { ...EVENT, all_day: true } });
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
    const kind = within(reminderRows()[0]).getByRole('combobox', { name: /Typ|Type/ });
    expect((kind as HTMLSelectElement).value).toBe('on_day');
    expect(within(reminderRows()[0]).queryByLabelText(/Eigene Uhrzeit|Own time/)).toBeNull();
  });
});

describe('EventDialog → creating an appointment', () => {
  async function openCreate(calendarDefaults: DefaultReminder[]) {
    defaults = calendarDefaults;
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog
          isOpen
          onClose={() => {}}
          event={null}
          defaultCalendarId="cal-work"
        />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i });
  }

  it('offers the defaults of an all-day appointment as whole days', async () => {
    // The host writes an attached default into a new all-day appointment
    // rounded to whole days (`apply_default_reminder_policy`); the row offered
    // here says the same, and follows the all-day switch while untouched.
    await openCreate([ATTACHED]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
    fireEvent.click(screen.getByRole('checkbox', { name: /Ganztägig|All day/i }));
    await waitFor(() => {
      const kind = within(reminderRows()[0]).getByRole('combobox', { name: /Typ|Type/ });
      expect((kind as HTMLSelectElement).value).toBe('on_day');
    });
  });

  it("offers the calendar's attached defaults as editable rows", async () => {
    // They would be written in on save either way. Showing them is what lets
    // the user see, change or remove one BEFORE it lands on the appointment.
    await openCreate([ATTACHED]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
    const applies = screen.getAllByRole('combobox', { name: /Gilt|Applies/i });
    expect(applies.map((el) => (el as HTMLSelectElement).value)).toEqual(['attach']);
  });

  it('never offers an "only in Aperio" default as a row', async () => {
    // That one fires beside the appointment's own reminders rather than
    // instead of them, so a row for it would lie about what editing it does.
    await openCreate([IN_APERIO]);
    await waitFor(() =>
      expect(screen.getByRole('combobox', { name: /kalender/i })).toBeInTheDocument(),
    );
    expect(reminderRows()).toHaveLength(0);
  });

  it('tells the host no reminder choice was made when nothing was touched', async () => {
    // The POSITIVE half of `use_calendar_defaults`, which nothing pinned: only
    // this flag lets the host write a calendar's attached default into the new
    // appointment. Silently sending `false` would leave the alarm off the
    // provider — the appointment saves, the editor looks right, and only a
    // phone that stays quiet would ever say otherwise.
    savedEvent.current = { ...EVENT, reminders: [] };
    await openCreate([IN_APERIO]);
    await waitFor(() =>
      expect(screen.getByRole('combobox', { name: /kalender/i })).toBeInTheDocument(),
    );

    const title = screen.getByRole('combobox', { name: /^titel$|^title$/i });
    fireEvent.change(title, { target: { value: 'Zahnarzt' } });
    fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'create_event')).toBe(true),
    );
    const create = invokeMock.mock.calls.find((call) => call[0] === 'create_event');
    const payload = (
      create?.[1] as { request: { reminders: unknown[]; use_calendar_defaults?: boolean } }
    ).request;
    expect(payload.reminders).toEqual([]);
    expect(payload.use_calendar_defaults).toBe(true);
  });

  it('sends nothing when the user removes what was offered', async () => {
    savedEvent.current = { ...EVENT, reminders: [] };
    await openCreate([ATTACHED]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
    fireEvent.click(screen.getByRole('button', { name: /Erinnerung 1 entfernen|Remove reminder 1/i }));
    await waitFor(() => expect(reminderRows()).toHaveLength(0));

    // A title is required, so the save would be refused without one.
    const title = screen.getByRole('combobox', { name: /^titel$|^title$/i });
    fireEvent.change(title, { target: { value: 'Zahnarzt' } });
    fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'create_event')).toBe(true),
    );
    const create = invokeMock.mock.calls.find((call) => call[0] === 'create_event');
    const payload = (create?.[1] as { request: { reminders: unknown[]; use_calendar_defaults?: boolean } })
      .request;
    expect(payload.reminders).toEqual([]);
    // The removal is a decision, so the host must not put them back.
    expect(payload.use_calendar_defaults).toBe(false);
  });
});

describe('EventDialog → reminders Aperio keeps for this event', () => {
  it('shows a private reminder beside the ones on the appointment', async () => {
    // The event carries one alarm the provider stores; Aperio keeps a second
    // one for this appointment alone. Both belong in the list — the row says
    // which is which.
    privateRows.current = [
      {
        calendar_id: 'cal-work',
        event_id: 'ev-1',
        reminders: [{ kind: { type: 'relative', minutes_before: 1440 }, sound: null }],
        title: 'Zahnarzt',
        starts_at: '2026-06-15T09:00:00.000Z',
        updated_at: '2026-06-01T10:00:00.000Z',
      },
    ];
    const withOwn = {
      ...EVENT,
      reminders: [{ kind: { type: 'relative', minutes_before: 15 }, sound: null }],
    } as unknown as CalendarEvent;
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={withOwn} />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i });
    await waitFor(() => expect(reminderRows()).toHaveLength(2));
    // Each row says where it applies — the choice only exists for a calendar
    // somebody else can read, which this one is.
    const applies = screen.getAllByRole('combobox', { name: /Gilt|Applies/i });
    expect(applies).toHaveLength(2);
    expect(applies.map((el) => (el as HTMLSelectElement).value)).toEqual([
      'attach',
      'local',
    ]);
  });

  it('keeps them when an unrelated edit is saved without touching reminders', async () => {
    // The event carries no reminder of its own and the calendar has an
    // ATTACHED default, so the dialog is in its "keep as default" state — the
    // gate that governs the WIRE list. It must not speak for the private rows:
    // saving after changing only the location once deleted them here and, over
    // sync, on every other device.
    const stored = [
      { kind: { type: 'relative', minutes_before: 1440 }, sound: null },
    ];
    privateRows.current = [
      {
        calendar_id: 'cal-work',
        event_id: 'ev-1',
        reminders: stored,
        title: 'Zahnarzt',
        starts_at: '2026-06-15T09:00:00.000Z',
        updated_at: '2026-06-01T10:00:00.000Z',
      },
    ];
    savedEvent.current = { ...EVENT, reminders: [] };
    await openEditor([ATTACHED]);
    // Two rows: the calendar's attached default, and the private one.
    await waitFor(() => expect(reminderRows()).toHaveLength(2));

    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    // The save is done once the event itself went out; `act` is deliberately
    // not used here — it would keep flushing this dialog's own re-renders.
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
    );

    const wrote = invokeMock.mock.calls.filter(
      (call) => call[0] === 'set_event_local_reminders',
    );
    // Either nothing was written, or exactly what was stored — never an
    // empty list, which is what deleted them.
    for (const call of wrote) {
      const payload = call[1] as { reminders: unknown } | undefined;
      expect(payload?.reminders).toEqual(stored);
    }
  });

  /** The private-reminder writes the save sent, in order. */
  /** What each request to detach an occurrence was given. */
  const detaches = () =>
    invokeMock.mock.calls
      .filter((call) => call[0] === 'detach_occurrence')
      .map((call) => (call[1] as { detach: { occurrence: string } }).detach);
  const privateWrites = () =>
    invokeMock.mock.calls
      .filter((call) => call[0] === 'set_event_local_reminders')
      .map((call) => {
        // The client sends the host's camelCase argument names.
        const args = call[1] as {
          calendarId: string;
          eventId: string;
          reminders: unknown[];
          title: string;
          startsAt: string;
        };
        return {
          calendar_id: args.calendarId,
          event_id: args.eventId,
          reminders: args.reminders,
          title: args.title,
          starts_at: args.startsAt,
        };
      });

  const STORED = [{ kind: { type: 'relative', minutes_before: 1440 }, sound: null }];
  const storedRow = (eventId: string) => ({
    calendar_id: 'cal-work',
    event_id: eventId,
    reminders: STORED,
    title: 'Zahnarzt',
    starts_at: '2026-06-15T09:00:00.000Z',
    updated_at: '2026-06-01T10:00:00.000Z',
  });

  /** One occurrence of a weekly series, as the grid hands it over. */
  const OCCURRENCE = {
    ...EVENT,
    id: 'series-1@2026-06-15T09:00:00.000Z',
    series_id: 'series-1',
    occurrence_start: '2026-06-15T09:00:00.000Z',
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
    tzid: null,
  } as unknown as CalendarEvent;

  it('moves them to the id a save minted, and retires the old key without a signature', async () => {
    // Exchange mints a new id on every save. The old key is emptied so a peer
    // holding the old list stops firing — and without a signature, so the
    // scan never carries it onto the event under its new id, or onto a twin
    // with the same title and start, where the later write would empty it.
    // The new row describes the event as SAVED, renamed and moved.
    privateRows.current = [storedRow('ev-1')];
    savedEvent.current = {
      ...EVENT,
      id: 'ev-1-reminted',
      title: 'Zahnarzt Dr. X',
      start: '2026-06-15T10:00:00.000Z',
      end: '2026-06-15T11:00:00.000Z',
      reminders: [],
    };
    await openEditor([]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Zahnarzt Dr. X' },
    });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(privateWrites()).toHaveLength(2));

    expect(privateWrites()).toEqual([
      {
        calendar_id: 'cal-work',
        event_id: 'ev-1-reminted',
        reminders: STORED,
        title: 'Zahnarzt Dr. X',
        starts_at: '2026-06-15T10:00:00.000Z',
      },
      { calendar_id: 'cal-work', event_id: 'ev-1', reminders: [], title: '', starts_at: '' },
    ]);
  });

  it('writes the removal of the last one', async () => {
    // The only private reminder, removed: that is a decision, and it has to
    // reach the store — or it goes on ringing here and on every device.
    privateRows.current = [storedRow('ev-1')];
    savedEvent.current = { ...EVENT, reminders: [] };
    await openEditor([]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.click(screen.getByRole('button', { name: /Erinnerung 1 entfernen|Remove reminder 1/i }));
    await waitFor(() => expect(reminderRows()).toHaveLength(0));
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(privateWrites()).toHaveLength(1));

    expect(privateWrites()).toEqual([
      {
        calendar_id: 'cal-work',
        event_id: 'ev-1',
        reminders: [],
        title: 'Zahnarzt',
        starts_at: EVENT.start,
      },
    ]);
  });

  it('empties the private list when its last reminder moves onto the appointment', async () => {
    // Otherwise it rings twice: once from the provider, once from Aperio.
    privateRows.current = [storedRow('ev-1')];
    savedEvent.current = { ...EVENT, reminders: STORED };
    await openEditor([]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.change(screen.getByRole('combobox', { name: /Gilt|Applies/i }), {
      target: { value: 'attach' },
    });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(privateWrites()).toHaveLength(1));

    expect(privateWrites()).toEqual([
      expect.objectContaining({ calendar_id: 'cal-work', event_id: 'ev-1', reminders: [] }),
    ]);
    const update = invokeMock.mock.calls.find((call) => call[0] === 'update_event');
    expect((update?.[1] as { event: { reminders: unknown[] } }).event.reminders).toEqual(STORED);
  });

  it('says that nothing was saved when the event of its own cannot be created', async () => {
    createFails.current = true;
    await openEditor([], { event: OCCURRENCE, initialScope: 'occurrence' });
    fireEvent.change(screen.getByRole('combobox', { name: /kalender/i }), {
      target: { value: 'cal-home' },
    });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(detaches()).toHaveLength(1));
    await waitFor(() => expect(screen.getByRole('alert')).toBeInTheDocument());

    // It is one request: nothing goes out beside it.
    expect(privateWrites()).toEqual([]);
  });

  it('hands the private reminders over with the split of a series', async () => {
    // The head keeps every week before the split: emptying its key would
    // silence them on every device. The core stores them for the new series.
    seriesMaster.current = {
      ...EVENT,
      id: 'series-1',
      start: '2026-06-01T09:00:00.000Z',
      end: '2026-06-01T10:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
      tzid: null,
    };
    privateRows.current = [storedRow('series-1')];
    await openEditor([], { event: OCCURRENCE, initialScope: 'this_and_future' });
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    const splits = () => invokeMock.mock.calls.filter((call) => call[0] === 'split_series');
    await waitFor(() => expect(splits()).toHaveLength(1));

    const { opened, tail, private_reminders } = splitAsked(splits()[0][1]);
    expect(opened.id).toBe('series-1');
    expect(tail.calendar_id).toBe('cal-work');
    expect(private_reminders).toEqual(STORED);
    expect(privateWrites()).toEqual([]);
  });

  it('sends the private reminders along when one occurrence is carved out', async () => {
    // The series lives on without this one slot: emptying its key would
    // silence every other week, on every device.
    privateRows.current = [storedRow('series-1')];
    await openEditor([], { event: OCCURRENCE, initialScope: 'occurrence' });
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(detaches()).toHaveLength(1));

    expect(detaches()[0]).toMatchObject({
      calendar_id: 'cal-work',
      series: 'series-1',
      event: { calendar_id: 'cal-work' },
      private_reminders: STORED,
    });
    expect(Date.parse(detaches()[0].occurrence)).toBe(Date.parse(OCCURRENCE.start));
    // One request does it all.
    const writes = invokeMock.mock.calls.map((call) => call[0]);
    const alone = ['create_event', 'add_event_exdate', 'update_event'];
    expect(writes.filter((command) => alone.includes(command))).toEqual([]);
    expect(privateWrites()).toEqual([]);
  });

  it('says where the original of a carve-out stayed when a busy provider kept it, and only closes', async () => {
    // The event of its own stands: "nothing was changed" would invite a second
    // save and a second copy (decision 277); the sentence names the calendar the
    // occurrence is still in.
    slotKept.current = 'busy';
    privateRows.current = [storedRow('series-1')];
    await openEditor([], { event: OCCURRENCE, initialScope: 'occurrence' });
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    // In its own calendar nothing moved: the sentence says it was saved as
    // an event of its own, and not to save again.
    expect(
      await screen.findByText(/als eigener Termin gespeichert, aber der Termin der Serie in „Arbeit“/),
    ).toBeTruthy();
    // The save has settled: no update lands after the test.
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: /speichern|save/i })).toBeNull(),
    );
    expect(screen.queryByText(/nichts geändert/i)).toBeNull();
    expect(detaches()).toHaveLength(1);
  });

  it('carves an occurrence out of its series when the save moves it to another calendar', async () => {
    // Even on a calendar that keeps exceptions: an exception only exists
    // inside its series, and the series is not going anywhere.
    (CALENDARS[0] as { stores_occurrence_exceptions?: boolean }).stores_occurrence_exceptions =
      true;
    privateRows.current = [storedRow('series-1')];
    await openEditor([], { event: OCCURRENCE, initialScope: 'occurrence' });
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.change(screen.getByRole('combobox', { name: /kalender/i }), {
      target: { value: 'cal-home' },
    });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(detaches()).toHaveLength(1));

    expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(false);
    // The series is looked for in the calendar it is in.
    expect(detaches()[0]).toMatchObject({
      calendar_id: 'cal-work',
      event: { calendar_id: 'cal-home' },
      private_reminders: STORED,
    });
  });

  it('offers no placement choice on a calendar only Aperio reads', async () => {
    const previous = STORE.calendars;
    STORE.calendars = [
      { ...CALENDARS[0], account_id: 'local' } as unknown as Calendar,
    ];
    try {
      await openEditor([ATTACHED]);
      await waitFor(() => expect(reminderRows()).toHaveLength(1));
      expect(screen.queryAllByRole('combobox', { name: /Gilt|Applies/i })).toHaveLength(0);
    } finally {
      STORE.calendars = previous;
    }
  });
});
