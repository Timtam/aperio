import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';

/**
 * A calendar's own signature stands in a new appointment by itself and goes
 * with the calendar while nobody touched it. Taken out by hand it stays out.
 */

const invokeMock = vi.hoisted(() => vi.fn(() => Promise.resolve([])));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const calendar = (id: string, name: string) =>
  ({ id, name, read_only: false, account_id: 'local' }) as unknown as Calendar;
const STORE = {
  calendars: [calendar('cal-work', 'Arbeit'), calendar('cal-home', 'Privat')],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work', 'cal-home']) as ReadonlySet<string>,
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {}, invalidateData: () => {} };
const REMINDERS = { getDefaultsFor: () => [] };
const OFFERS: { events: CalendarEvent[] } = { events: [] };
const SIGNATURES = {
  'cal-work': { id: 's1', name: 'Büro', body: 'Raum 12' },
  'cal-home': { id: 's2', name: 'Zuhause', body: 'Bitte klingeln' },
};

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/useSignatures', async () => ({
  ...(await vi.importActual<typeof import('../state/useSignatures')>('../state/useSignatures')),
  useSignatures: () => ({
    signatures: Object.values(SIGNATURES),
    loading: false,
    save: async () => {},
    forCalendar: (id: string) => SIGNATURES[id as keyof typeof SIGNATURES] ?? null,
    bind: async () => {},
  }),
}));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));
vi.mock('../state/useTitleSuggestions', async () => ({
  ...(await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  )),
  useTitleSuggestions: () => OFFERS.events,
}));

afterEach(() => {
  document.body.innerHTML = '';
  OFFERS.events = [];
});

/** An earlier appointment that ends with the signature of `cal-work`. */
const earlier = (calendarId: string) =>
  ({
    id: 'ev-earlier',
    calendar_id: calendarId,
    title: 'Zahnarzt',
    description: 'Karte mitbringen\n\n-- \nRaum 12',
    location: null,
    start: '2026-06-15T09:00:00.000Z',
    end: '2026-06-15T10:00:00.000Z',
    all_day: false,
    recurrence: null,
    color_label: null,
    reminders: [],
    attendees: [],
  }) as unknown as CalendarEvent;

const description = () =>
  screen.getByRole('textbox', { name: 'Beschreibung' }) as HTMLTextAreaElement;

async function openNew(prefillFrom?: CalendarEvent) {
  const { EventDialog } = await import('./EventDialog');
  const dialog = () => (
    <StrictMode>
      <EventDialog
        isOpen
        onClose={() => {}}
        event={null}
        defaultCalendarId="cal-work"
        prefillFrom={prefillFrom}
      />
    </StrictMode>
  );
  const { rerender } = render(dialog());
  await waitFor(() => expect(description().value).toContain('Raum 12'), { timeout: 8000 });
  return () => rerender(dialog());
}

async function pickCalendar(id: string) {
  await act(async () => {
    fireEvent.change(screen.getByRole('combobox', { name: /kalender/i }), {
      target: { value: id },
    });
  });
}

describe('EventDialog → the signature of a new appointment', () => {
  it('goes with the calendar while nobody touched it', async () => {
    await openNew();
    await pickCalendar('cal-home');
    expect(description().value).toContain('Bitte klingeln');
    expect(description().value).not.toContain('Raum 12');
  });

  it('stays out once it was taken out', async () => {
    await openNew();
    fireEvent.change(description(), { target: { value: 'Nur mein Text' } });
    await pickCalendar('cal-home');
    expect(description().value).toBe('Nur mein Text');
  });

  it('stays out when the calendars are read again and nothing else was changed', async () => {
    const again = await openNew();
    fireEvent.change(description(), { target: { value: '' } });
    STORE.calendars = [...STORE.calendars];
    await act(async () => again());
    expect(description().value).toBe('');
  });

  it('goes with the calendar when an earlier appointment brought the same one', async () => {
    await openNew(earlier('cal-work'));
    await waitFor(() => expect(description().value).toContain('Karte mitbringen'));
    await pickCalendar('cal-home');
    expect(description().value).toContain('Karte mitbringen');
    expect(description().value).toContain('Bitte klingeln');
    expect(description().value).not.toContain('Raum 12');
  });

  it('stays with an earlier appointment that brought it from another calendar', async () => {
    await openNew(earlier('cal-home'));
    await waitFor(() => expect(description().value).toContain('Karte mitbringen'));
    expect(screen.getByRole('combobox', { name: /kalender/i })).toHaveValue('cal-home');
    expect(description().value).toBe(earlier('cal-home').description);
  });

  it('stays with an offer taken in the editor that brought it from another calendar', async () => {
    OFFERS.events = [earlier('cal-home')];
    await openNew();
    const title = screen.getByRole('combobox', { name: /titel/i });
    await act(async () => {
      fireEvent.focus(title);
      fireEvent.change(title, { target: { value: 'Zahn' } });
    });
    await act(async () => {
      fireEvent.mouseDown(screen.getByRole('option', { name: /Zahnarzt/ }));
    });
    expect(screen.getByRole('combobox', { name: /kalender/i })).toHaveValue('cal-home');
    expect(description().value).toBe(earlier('cal-home').description);
  });
});
