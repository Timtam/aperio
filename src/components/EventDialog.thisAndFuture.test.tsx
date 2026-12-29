import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import { occurrenceOfSeries } from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/types';
import { words } from '../testing/removals';
import { saved, savedBy, written } from '../testing/saving';

/**
 * "This and all following", edited in the editor: the series as it was when the form opened,
 * the occurrence it is cut at, and what the form shows. How the series is cut, and what became
 * of it, is the core's (`cal_core::event_edit`, `host_core::event_edit`); at its first
 * occurrence there is nothing to cut, and the series itself is written (decision 118).
 */

const { invokeMock, onFile, announced, announce, openEventGroupCarry } = vi.hoisted(() => {
  const announced: string[] = [];
  const announce = (message: string) => {
    announced.push(message);
  };
  const onFile = {
    series: null as unknown,
    groups: [] as unknown[],
    /** What becomes of a save, where it does not just stand. */
    answer: null as ((payload: unknown) => unknown) | null,
  };
  const openEventGroupCarry = vi.fn();
  const invokeMock = vi.fn(async (command: string, payload?: unknown) => {
    switch (command) {
      case 'save_event':
        return onFile.answer ? onFile.answer(payload) : saved(payload);
      case 'get_event_by_id':
        return onFile.series;
      case 'event_groups_for_events':
        return onFile.groups;
      case 'calendar_current_user_email':
      case 'get_user_pref':
        return null;
      default:
        return [];
    }
  });
  return { invokeMock, onFile, announced, announce, openEventGroupCarry };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS: Calendar[] = [
  { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'acc-icloud' } as unknown as Calendar,
  { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'local' } as unknown as Calendar,
];

/** A weekly Monday 09:00 series in Berlin summer time; one July Monday excluded. */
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
    exceptions: ['2026-07-13T07:00:00.000Z'],
  },
  tzid: 'Europe/Berlin',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

/** An occurrence of SERIES, as the views expand it. */
const occurrenceAt = (iso: string, end: string) =>
  ({
    ...SERIES,
    id: `ev-series@${iso}`,
    series_id: 'ev-series',
    occurrence_start: iso,
    start: iso,
    end,
  }) as unknown as CalendarEvent;
const JULY = occurrenceAt('2026-07-06T07:00:00.000Z', '2026-07-06T08:00:00.000Z');

const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work']),
};
const DIALOG_STATE = { openEventGroupCarry };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});
// The rule picker, reduced to the rule it shows and three buttons: a plain
// weekly rule, a fortnightly one that ends after ten times, and none.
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
      <button type="button" onClick={() => onChange('FREQ=WEEKLY;INTERVAL=2;COUNT=10')}>
        fortnightly ten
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
  onFile.groups = [];
  onFile.answer = null;
  delete (CALENDARS[0] as { time_zones?: unknown }).time_zones;
  openEventGroupCarry.mockClear();
  announced.length = 0;
  vi.restoreAllMocks();
});

/** Pretend the device is in Berlin, whatever zone the test machine is in. */
function deviceInBerlin() {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: 'Europe/Berlin',
  });
}

const sent = () => savedBy(invokeMock.mock.calls);

async function open(event: CalendarEvent, onClose: () => void = () => {}) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={onClose} event={event} initialScope="this_and_future" />
    </StrictMode>,
  );
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
  // The series it loads settles first: an untouched form takes its edges
  // (E9, K8), and a field typed in the same commit would be reset with it.
  await act(async () => {});
}

const retitle = () =>
  fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
    target: { value: 'Teamrunde neu' },
  });

const setStartTime = (value: string) =>
  fireEvent.change(screen.getByLabelText(/startzeit|start time/i), { target: { value } });

const save = () => fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));

/** Saves, and answers what was handed over. */
async function handedOver() {
  save();
  await waitFor(() => expect(sent()).toHaveLength(1));
  return sent()[0];
}

/** The day the form shows for an instant, `days` on: "this and all following"
 *  stands on the series' clock (21a), Berlin here, whatever clock this
 *  machine runs on. */
const dayOn = (iso: string, days = 0) =>
  new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Europe/Berlin',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(new Date(Date.parse(iso) + days * 86_400_000));

describe('EventDialog → "this and all following"', () => {
  it('hands over the series as it was when the form opened, and where it is cut', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    const onClose = vi.fn();
    await open(JULY, onClose);
    // Somebody changes it meanwhile: the core compares.
    onFile.series = { ...SERIES, location: 'Raum 3' };
    retitle();
    const { opened, edited } = await handedOver();
    const { start, end } = JULY;
    const shown = { id: 'ev-series', start };
    const where = { scope: 'this_and_future', occurrence: start };
    expect(opened).toMatchObject({ ...where, shown, series: SERIES });
    const repeat = { rrule: 'FREQ=WEEKLY;BYDAY=MO', set: null };
    expect(edited).toMatchObject({ title: 'Teamrunde neu', start, end, repeat });
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  // Changed on another device since the row was drawn: "could not be loaded" would send the
  // user to retry what a retry cannot fix. The other is the row of an occurrence that was
  // changed on its own: the scope prompt opens the series at its slot (H15, H16).
  const GONE = { ...SERIES, recurrence: null } as unknown as CalendarEvent;
  it.each([
    ['an occurrence', JULY],
    ['a changed one', occurrenceOfSeries(GONE, JULY.start) as unknown as CalendarEvent],
  ])('says that the series no longer repeats, and saves nothing: %s', async (_, row) => {
    deviceInBerlin();
    onFile.series = GONE;
    await open(row);
    save();
    await screen.findByText(/wiederholt sich nicht mehr/i);
    expect(sent()).toHaveLength(0);
  });

  const member = (event_id: string) => ({
    calendar_id: event_id === 'ev-copy' ? 'cal-home' : 'cal-work',
    event_id,
    title: 'Teamrunde',
    starts_at: SERIES.start,
    added_at: '2026-06-01T00:00:00Z',
  });
  const groupOf = (event_id: string) => ({
    id: 'g1',
    created_at: '2026-06-01T00:00:00Z',
    updated_at: '2026-06-01T00:00:00Z',
    members: [member(event_id), member('ev-copy')],
  });

  // Exchange folds its ChangeKey into the id, and the host moves the membership onto the new
  // one: under the old id the series would be in no group (Toni's manual round, 2026-11-28).
  const renamed = { id: 'ev-series|ck2' };
  it.each([
    ['written whole', 'from_first', renamed, null, 'ev-series|ck2'],
    ['cut', 'rest', { id: 'tail-1' }, { ...SERIES, ...renamed }, 'tail-1'],
  ] as const)(
    'offers it to the copies by the id it has now: %s',
    async (_, part, now, head, successor) => {
      deviceInBerlin();
      onFile.series = SERIES;
      onFile.groups = [groupOf('ev-series|ck2')];
      onFile.answer = (payload) =>
        saved(payload, { written: { ...written(payload, part, now), head } });
      await open(JULY);
      retitle();
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      expect(openEventGroupCarry.mock.calls[0][0]).toMatchObject({
        scope: 'future',
        occurrence: JULY.start,
        before: { title: 'Teamrunde', start: JULY.start },
        after: { title: 'Teamrunde neu', start: JULY.start },
        anchor: { event_id: 'ev-series|ck2' },
        successor: { event_id: successor },
      });
    },
  );

  it('goes on to the other copies once the notice is closed, by Escape too, and once (146)', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.groups = [groupOf('ev-series')];
    const said = words('Die Serie steht möglicherweise doppelt da.');
    onFile.answer = (payload) =>
      saved(payload, { said, notice: true, written: written(payload, 'rest', { id: 'tail-1' }) });
    await open(JULY);
    retitle();
    save();
    const notice = await screen.findByText(/möglicherweise doppelt/);
    // Nothing goes on while the notice is up.
    expect(openEventGroupCarry).not.toHaveBeenCalled();

    fireEvent.keyDown(notice, { key: 'Escape' });
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    // The notice stays until the carry replaces it, and goes on no second time.
    fireEvent.keyDown(screen.getByText(/möglicherweise doppelt/), { key: 'Escape' });
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(openEventGroupCarry).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('button', { name: /speichern|save/i })).toBeNull();
  });

  it('does not close while it saves: Escape waits for the outcome', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.answer = () => new Promise(() => {});
    const onClose = vi.fn();
    await open(JULY, onClose);
    await handedOver();
    fireEvent.keyDown(screen.getByRole('combobox', { name: /kalender/i }), { key: 'Escape' });
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe('EventDialog → the rule moves with "this and all following" (189, 192-197)', () => {
  const ruleShown = () => screen.getByRole('status', { name: 'rule shown' }).textContent;
  const setStartDate = (value: string) =>
    fireEvent.change(screen.getByLabelText(/^beginnt am$|^start date$|^startdatum$/i), {
      target: { value },
    });

  it('shows "every Tuesday" when the date moves to a Tuesday', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=MO');
    setStartDate(dayOn(JULY.start, 1));
    // In the field before anything is saved (197).
    expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=TU');
    // As the rule stands on file: the core moves it.
    const repeat = { rrule: 'FREQ=WEEKLY;BYDAY=MO', set: null };
    const { edited } = await handedOver();
    expect(edited).toMatchObject({ start: '2026-07-07T07:00:00.000Z', repeat });
  });

  it('says beside the rule that it cannot move with the date (193)', async () => {
    deviceInBerlin();
    // The first Monday of each month; 6 July is one.
    const firstMonday = {
      ...SERIES,
      start: '2026-06-01T07:00:00.000Z',
      end: '2026-06-01T08:00:00.000Z',
      recurrence: { rrule: 'FREQ=MONTHLY;BYDAY=1MO', exceptions: [] },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent;
    onFile.series = firstMonday;
    await open({
      ...firstMonday,
      id: 'ev-series@2026-07-06T07:00:00.000Z',
      series_id: 'ev-series',
      occurrence_start: '2026-07-06T07:00:00.000Z',
      start: '2026-07-06T07:00:00.000Z',
      end: '2026-07-06T08:00:00.000Z',
    } as unknown as CalendarEvent);
    setStartDate(dayOn('2026-07-06T07:00:00.000Z', 1));
    // The field keeps the rule, and says why on the way to it — focusable, so
    // a screen reader in the dialog's application role stops on it.
    expect(ruleShown()).toBe('FREQ=MONTHLY;BYDAY=1MO');
    const hint = screen.getByText(
      /kann nicht mit dem neuen Datum oder der neuen Uhrzeit wandern|cannot move with the new date or time/,
    );
    expect(hint.getAttribute('tabindex')).toBe('0');
  });

  it('says at which start a rule was set after the date moved', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    setStartDate(dayOn(JULY.start, 1));
    fireEvent.click(screen.getByRole('button', { name: 'weekly' }));
    expect(ruleShown()).toBe('FREQ=WEEKLY');
    const set = { at: '2026-07-07T07:00:00.000Z', all_day: false };
    const { edited } = await handedOver();
    expect(edited.repeat).toMatchObject({ rrule: 'FREQ=WEEKLY', set });
  });
});

describe('EventDialog → the zones "this and all following" is saved with (2g-2c)', () => {
  /** Mondays all day from 15 June, on the device's days, without a zone. */
  const DAYS = {
    ...SERIES,
    start: new Date(2026, 5, 15).toISOString(),
    end: new Date(2026, 5, 16).toISOString(),
    all_day: true,
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    tzid: null,
    end_tzid: null,
  } as unknown as CalendarEvent;
  /** Mondays at 09:00 in Berlin, ending on New York's clock (E7). */
  const FLIGHT = { ...SERIES, end_tzid: 'America/New_York' } as unknown as CalendarEvent;
  const occurrenceOf = (series: CalendarEvent, iso: string) =>
    ({
      ...series,
      id: `ev-series@${iso}`,
      series_id: 'ev-series',
      occurrence_start: iso,
      start: iso,
      end: new Date(Date.parse(iso) + Date.parse(series.end) - Date.parse(series.start)).toISOString(),
    }) as unknown as CalendarEvent;
  /** All-day off, and the start at 09:00 on the fields' clock. */
  const timesAtNine = () => {
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    setStartTime('09:00');
  };
  it("gives a tail without repeat that gets times this device's zone (E1)", async () => {
    deviceInBerlin();
    onFile.series = DAYS;
    await open(occurrenceOf(DAYS, new Date(2026, 6, 6).toISOString()));
    fireEvent.click(screen.getByRole('button', { name: 'never' }));
    timesAtNine();
    const zones = { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' };
    const { edited } = await handedOver();
    expect(edited).toMatchObject({ all_day: false, repeat: { rrule: null }, ...zones });
  });

  it("keeps the series' own end zone (E7)", async () => {
    deviceInBerlin();
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    retitle();
    const zones = { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
    expect((await handedOver()).edited).toMatchObject(zones);
  });

  it('gives it no zone where its calendar keeps none', async () => {
    deviceInBerlin();
    // A plugin's calendar that declares it stores no zones.
    (CALENDARS[0] as { time_zones?: unknown }).time_zones = 'none';
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    retitle();
    expect((await handedOver()).edited).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('gives it no zone once it is all-day', async () => {
    deviceInBerlin();
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    const none = { all_day: true, tzid: null, end_tzid: null };
    expect((await handedOver()).edited).toMatchObject(none);
  });

  it('keeps both zones where the repeat is cleared while it stays timed (F2)', async () => {
    deviceInBerlin();
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    fireEvent.click(screen.getByRole('button', { name: 'never' }));
    const zones = { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
    const { edited } = await handedOver();
    expect(edited).toMatchObject({ repeat: { rrule: null }, ...zones });
  });
});
