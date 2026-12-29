import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { DefaultReminder } from '@aperio/shared';
import type { Calendar, CalendarEvent } from '../api/types';
import { saved, savedBy } from '../testing/saving';
import { stored } from '../testing/settingsHost';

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
/** What the host would return for `get_event_by_id` — the series an occurrence is of. */
const seriesMaster = vi.hoisted(() => ({ current: null as unknown }));
const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, payload?: unknown) => {
    if (command === 'list_event_local_reminders') return Promise.resolve(privateRows.current);
    if (command === 'get_event_by_id' && seriesMaster.current) {
      return Promise.resolve(seriesMaster.current);
    }
    if (command === 'save_event') return Promise.resolve(saved(payload));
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
const DIALOG_STATE = { openEventGroupCarry: () => {} };
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => STORE,
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => DIALOG_STATE,
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<
    typeof import('../state/useTitleSuggestions')
  >('../state/useTitleSuggestions');
  return { ...actual, useTitleSuggestions: () => [] };
});

afterEach(() => {
  // Unmounted, so that the settings it shows are forgotten with it.
  cleanup();
  invokeMock.mockClear();
  privateRows.current = [];
  seriesMaster.current = null;
});

async function openEditor(
  calendarDefaults: DefaultReminder[],
  {
    event = EVENT,
    initialScope,
  }: { event?: CalendarEvent; initialScope?: 'occurrence' | 'this_and_future' | 'series' } = {},
) {
  for (const { id } of CALENDARS) stored.calendars[id] = { default_reminders: calendarDefaults };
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

const sent = () => savedBy(invokeMock.mock.calls);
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
    for (const { id } of CALENDARS) stored.calendars[id] = { default_reminders: calendarDefaults };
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
    await openCreate([IN_APERIO]);
    await waitFor(() =>
      expect(screen.getByRole('combobox', { name: /kalender/i })).toBeInTheDocument(),
    );

    const title = screen.getByRole('combobox', { name: /^titel$|^title$/i });
    fireEvent.change(title, { target: { value: 'Zahnarzt' } });
    fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0]).toMatchObject({ use_calendar_defaults: true, edited: { reminders: [] } });
  });

  it('sends nothing when the user removes what was offered', async () => {
    await openCreate([ATTACHED]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));
    fireEvent.click(screen.getByRole('button', { name: /Erinnerung 1 entfernen|Remove reminder 1/i }));
    await waitFor(() => expect(reminderRows()).toHaveLength(0));

    // A title is required, so the save would be refused without one.
    const title = screen.getByRole('combobox', { name: /^titel$|^title$/i });
    fireEvent.change(title, { target: { value: 'Zahnarzt' } });
    fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
    await waitFor(() => expect(sent()).toHaveLength(1));
    // The removal is a decision, so the host must not put them back.
    expect(sent()[0]).toMatchObject({ use_calendar_defaults: false, edited: { reminders: [] } });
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
    await openEditor([ATTACHED]);
    // Two rows: the calendar's attached default, and the private one.
    await waitFor(() => expect(reminderRows()).toHaveLength(2));

    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(sent()).toHaveLength(1));

    // Never an empty list, which is what deleted them.
    expect(sent()[0].private_reminders).toEqual(stored);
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

  it('writes the removal of the last one', async () => {
    // The only private reminder, removed: that is a decision, and it has to
    // reach the store — or it goes on ringing here and on every device.
    privateRows.current = [storedRow('ev-1')];
    await openEditor([]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.click(screen.getByRole('button', { name: /Erinnerung 1 entfernen|Remove reminder 1/i }));
    await waitFor(() => expect(reminderRows()).toHaveLength(0));
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].private_reminders).toEqual([]);
  });

  it('empties the private list when its last reminder moves onto the appointment', async () => {
    // Otherwise it rings twice: once from the provider, once from Aperio.
    privateRows.current = [storedRow('ev-1')];
    await openEditor([]);
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.change(screen.getByRole('combobox', { name: /Gilt|Applies/i }), {
      target: { value: 'attach' },
    });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0]).toMatchObject({ private_reminders: [], edited: { reminders: STORED } });
  });

  it('hands the private reminders over with the split of a series', async () => {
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
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0]).toMatchObject({
      opened: { scope: 'this_and_future', series: { id: 'series-1' } },
      private_reminders: STORED,
    });
  });

  it('hands them over with one occurrence too', async () => {
    privateRows.current = [storedRow('series-1')];
    await openEditor([], { event: OCCURRENCE, initialScope: 'occurrence' });
    await waitFor(() => expect(reminderRows()).toHaveLength(1));

    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(sent()).toHaveLength(1));
    const occurrence = OCCURRENCE.start;
    expect(sent()[0]).toMatchObject({
      opened: { scope: 'occurrence', occurrence, shown: { id: 'series-1' } },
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
