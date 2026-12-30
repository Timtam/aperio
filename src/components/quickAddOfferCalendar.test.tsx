import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { DialogStateProvider } from '../state/DialogState';
import { useDialogState } from '../state/dialogStateContext';

// Imported up front, not inside a test: the first test would otherwise pay
// for loading the whole dialog (1-3 s alone, many times that while the
// machine is busy) inside its own time limit, and a test that timed out
// while loading went on to render into the next one.
import { DialogHost } from './DialogHost';
import { offered } from '../testing/earlier';

/**
 * Toni's report: in the quick-add, the offer named the right calendar, and
 * the editor it opened ended on the TOP calendar (decisions 160 and 161).
 *
 * The whole path runs here — quick-add, accept, the editor it hands over to —
 * with only the wire faked, so what the editor's picker ends on is what the
 * user would hear on tabbing to it.
 */

const invokeMock = vi.hoisted(() =>
  vi.fn((command: string) => {
    if (command === 'get_user_pref') return Promise.resolve(null);
    return Promise.resolve([]);
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const LOCAL = { id: 'cal-local', name: 'Kalender', account_id: 'local', read_only: false } as unknown as Calendar;
const WORK = { id: 'cal-work', name: 'Arbeit', account_id: 'local', read_only: false } as unknown as Calendar;
const HOME = { id: 'cal-home', name: 'Privat', account_id: 'local', read_only: false } as unknown as Calendar;
const FEED = { id: 'cal-feed', name: 'Abo', account_id: 'local', read_only: true } as unknown as Calendar;

/** Not 60 minutes and not empty, so a refused fill can never look like the
 *  editor's own baseline (which would hide a refusal behind equality). */
function ev(id: string, calendar: string, start: string): CalendarEvent {
  return {
    id,
    calendar_id: calendar,
    title: 'Thomas Meeting',
    description: 'Agenda',
    location: null,
    start,
    end: new Date(Date.parse(start) + 45 * 60_000).toISOString(),
    all_day: false,
    recurrence: null,
    color_label: null,
    reminders: [],
    attendees: [],
  } as unknown as CalendarEvent;
}

const STATE: { calendars: Calendar[]; matches: CalendarEvent[] } = {
  calendars: [LOCAL, WORK, HOME],
  matches: [],
};
const STORE = {
  get calendars() {
    return STATE.calendars;
  },
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-local', 'cal-work', 'cal-home', 'cal-feed']),
};
const VIEW_STATE = {
  anchor: new Date('2026-06-20T08:00:00'),
};
const announce = vi.hoisted(() => vi.fn());

vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => STORE,
}));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<
    typeof import('../state/useTitleSuggestions')
  >('../state/useTitleSuggestions');
  return { ...actual, useTitleSuggestions: () => offered(STATE.matches, STATE.calendars) };
});

afterEach(() => {
  document.body.innerHTML = '';
  announce.mockClear();
  STATE.calendars = [LOCAL, WORK, HOME];
  STATE.matches = [];
});

async function mount(open: 'quickAdd' | 'editor') {
  function Opener() {
    const { openQuickAdd, openEventDialog } = useDialogState();
    return (
      <button
        type="button"
        onClick={() => (open === 'quickAdd' ? openQuickAdd({}) : openEventDialog(null))}
      >
        open
      </button>
    );
  }

  const tree = () => (
    <DialogStateProvider>
      <Opener />
      <DialogHost />
    </DialogStateProvider>
  );
  const view = render(tree());
  fireEvent.click(screen.getByRole('button', { name: 'open' }));
  // What the dialog loads as it opens lands inside act, before the test goes
  // on to type.
  await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
  return () => view.rerender(tree());
}

/** Type, take the offer of `calendar` or else the first, and return what it said and
 *  where the editor's calendar picker ends once every late read has landed. */
async function acceptOffer({
  calendar = '',
  beforeTyping,
}: { calendar?: string; beforeTyping?: () => void } = {}) {
  const title = await screen.findByRole('combobox', { name: /titel/i });
  beforeTyping?.();
  fireEvent.change(title, { target: { value: 'thomas' } });
  const options = await screen.findAllByRole('option', { name: /thomas/i });
  const at = options.findIndex((option) => option.textContent?.includes(calendar));
  const words = options[at].textContent;
  for (let step = 0; step <= at; step += 1) fireEvent.keyDown(title, { key: 'ArrowDown' });
  fireEvent.keyDown(title, { key: 'Enter' });
  const picker = (await screen.findByRole('combobox', {
    name: /kalender/i,
  })) as HTMLSelectElement;
  await act(() => new Promise((resolve) => setTimeout(resolve, 100)));
  return { words, picker };
}

const spoken = () => announce.mock.calls.map((c) => String(c[0]));

describe('quick-add → accept an offer → the editor', () => {
  it("opens the editor on the calendar the offer named", async () => {
    STATE.matches = [ev('ev-1', 'cal-work', '2026-06-15T09:00:00.000Z')];
    await mount('quickAdd');
    const { words, picker } = await acceptOffer();
    expect(words).toContain('Arbeit');
    expect(picker.value).toBe('cal-work');
  });

  it('takes the one you chose where one id stands in two calendars', async () => {
    STATE.matches = [
      ev('ev-1', 'cal-home', '2026-06-15T09:00:00.000Z'),
      { ...ev('ev-1', 'cal-work', '2026-05-15T09:00:00.000Z'), title: 'Thomas Meeting 2' },
    ];
    await mount('quickAdd');
    const { picker } = await acceptOffer({ calendar: 'Arbeit' });
    expect(picker.value).toBe('cal-work');
  });

  it('does not count arrowing through the picker and back as a choice', async () => {
    STATE.matches = [ev('ev-1', 'cal-work', '2026-06-15T09:00:00.000Z')];
    await mount('quickAdd');
    const beforeTyping = () => {
      // A closed select fires a change per arrow key.
      const select = screen.getByRole('combobox', { name: /kalender/i });
      fireEvent.change(select, { target: { value: 'cal-work' } });
      fireEvent.change(select, { target: { value: 'cal-local' } });
    };
    const { picker } = await acceptOffer({ beforeTyping });
    expect(picker.value).toBe('cal-work');
  });

  it('keeps a calendar the user left the picker on', async () => {
    STATE.matches = [ev('ev-1', 'cal-work', '2026-06-15T09:00:00.000Z')];
    await mount('quickAdd');
    const beforeTyping = () => {
      const select = screen.getByRole('combobox', { name: /kalender/i });
      fireEvent.change(select, { target: { value: 'cal-home' } });
    };
    const { picker } = await acceptOffer({ beforeTyping });
    expect(picker.value).toBe('cal-home');
  });

  it('says which calendar it takes when the offer can only come from a read-only one', async () => {
    STATE.calendars = [LOCAL, WORK, HOME, FEED];
    STATE.matches = [ev('feed-1', 'cal-feed', '2026-06-15T09:00:00.000Z')];
    await mount('quickAdd');
    const { words, picker } = await acceptOffer();
    expect(words).toContain('Abo, nur lesbar');
    expect(picker.value).toBe('cal-local');
    // The editor says the fill and the refusal as one sentence: the
    // quick-add's own "filled in" comes in the same frame and is replaced.
    expect(spoken().at(-1)).toBe(
      'Aus „Thomas Meeting" übernommen. Der Tag bleibt, wie er war. ' +
        '„Abo“ nimmt keine neuen Termine an. Der Termin kommt in „Kalender“.',
    );
  });

  it('says the refusal once, however often the catalog refreshes', async () => {
    // A bare hour with nothing else: filled from it, the editor's form equals
    // its own baseline, so a catalog refresh resets it as untouched and the
    // prefill lands again.
    STATE.calendars = [LOCAL, WORK, HOME, FEED];
    const bare = {
      ...ev('feed-1', 'cal-feed', '2026-06-15T09:00:00.000Z'),
      description: null,
      end: '2026-06-15T10:00:00.000Z',
    } as CalendarEvent;
    STATE.matches = [bare];
    const rerender = await mount('quickAdd');
    await acceptOffer();
    const refusals = () => spoken().filter((s) => s.includes('nimmt keine')).length;
    expect(refusals()).toBe(1);
    STATE.calendars = [...STATE.calendars];
    rerender();
    await act(() => new Promise((resolve) => setTimeout(resolve, 100)));
    expect(refusals()).toBe(1);
  });
});

describe("the editor's own title field", () => {
  it('takes the copy the offer named, and says the refusal with the fill', async () => {
    STATE.calendars = [LOCAL, WORK, HOME, FEED];
    STATE.matches = [ev('feed-1', 'cal-feed', '2026-06-15T09:00:00.000Z')];
    await mount('editor');
    const { picker } = await acceptOffer();
    expect(picker.value).toBe('cal-local');
    // ONE announcement: a second in the same frame would replace the first.
    const filled = spoken().filter((s) => s.includes('übernommen'));
    expect(filled).toEqual([
      'Aus „Thomas Meeting" übernommen. Der Tag bleibt, wie er war. ' +
        '„Abo“ nimmt keine neuen Termine an. Der Termin kommt in „Kalender“.',
    ]);
  });

  it('takes the one you chose where one id stands in two calendars', async () => {
    STATE.matches = [
      ev('ev-1', 'cal-home', '2026-06-15T09:00:00.000Z'),
      { ...ev('ev-1', 'cal-work', '2026-05-15T09:00:00.000Z'), title: 'Thomas Meeting 2' },
    ];
    await mount('editor');
    const { picker } = await acceptOffer({ calendar: 'Arbeit' });
    expect(picker.value).toBe('cal-work');
  });

  it('does not offer the same entries again after one was taken', async () => {
    STATE.matches = [ev('ev-1', 'cal-work', '2026-06-15T09:00:00.000Z')];
    await mount('editor');
    await acceptOffer();
    // The fill changed the title, so the offers come again for it: they must
    // not pop up by themselves and announce a count over the fill.
    STATE.matches = [ev('ev-1', 'cal-work', '2026-06-15T09:00:00.000Z')];
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(spoken().some((s) => s.includes('frühere'))).toBe(true);
    const afterFill = spoken().slice(
      spoken().findIndex((s) => s.includes('übernommen')),
    );
    expect(afterFill.some((s) => s.includes('frühere'))).toBe(false);
  });
});
