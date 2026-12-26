import { beforeEach, describe, expect, it, vi } from 'vitest';

import i18n from '../i18n';
import { aChange, anEvent } from '../testing/pendingChanges';

/**
 * Decisions on the phone as native alerts (Toni, 2026-11-30): the scope
 * question is a native alert on iOS and the app's own dialog on Android
 * (which shows only three buttons natively); an organizer's delete of an
 * occurrence asks the scope, then whether to notify; the editor's delete
 * takes its scope instead of asking it again. The phone has no test runner of
 * its own, so its modules run here, with React Native's Alert and Platform
 * replaced (`react-native` is a stub under test, see vitest.config.ts).
 */

const { alert, platform, sends, facts } = vi.hoisted(() => ({
  facts: { changes: [] as unknown[], meeting: null as unknown, ofDate: null as unknown },
  alert: vi.fn(),
  platform: { OS: 'ios' as 'ios' | 'android' },
  sends: {
    deleteEventByUser: vi.fn((..._args: unknown[]): Promise<unknown> => Promise.resolve(null)),
    skipOccurrenceByUser: vi.fn((..._args: unknown[]): Promise<unknown> => Promise.resolve(null)),
    deleteThisAndFuture: vi.fn((..._args: unknown[]) => Promise.resolve({ kind: 'cut' })),
  },
}));
vi.mock('react-native', () => ({ Alert: { alert }, Platform: platform }));
vi.mock('../../mobile/src/api/calendar', () => ({}));
vi.mock('../../mobile/src/api/accounts', () => ({
  listAccounts: () => Promise.resolve([{ id: 'google', display_name: 'Google' }]),
}));
vi.mock('../../mobile/src/api/pendingChanges', () => ({
  pendingChanges: () => Promise.resolve({ accounts: [], changes: facts.changes }),
}));
vi.mock('../../mobile/src/state/invitationSendOffers', () => ({
  deleteEventByUser: sends.deleteEventByUser,
  skipOccurrenceByUser: sends.skipOccurrenceByUser,
}));
vi.mock('../../mobile/src/state/deleteSeriesFromOccurrence', () => ({
  deleteThisAndFuture: sends.deleteThisAndFuture,
  meetingOfFollowing: () => Promise.resolve(facts.meeting),
}));
vi.mock('../../mobile/src/state/meetingToo', () => ({
  meetingToo: (_event: unknown, reach?: string) =>
    Promise.resolve(reach === 'occurrence' ? facts.ofDate : facts.meeting),
}));

/** The phone's modules, through paths the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const SCOPE = '../../mobile/src/state/eventScopeDialog';
const DELETE = '../../mobile/src/state/eventDeleteScope';

type Button = { text: string; style?: string; onPress?: () => void };
type Config = {
  title: string;
  message?: string;
  options: { key: string; label: string; destructive?: boolean; run: () => void }[];
  cancelLabel: string;
};
type ScopeModule = {
  showEventScopeDialog: (cfg: Config) => void;
  registerEventScopeDialog: (fn: (cfg: Config) => void) => () => void;
};
type DeleteModule = {
  confirmDeleteEvent: (
    ev: unknown,
    t: (key: string, values?: Record<string, unknown>) => string,
    onSuccess: (message: string) => void,
    onError: (message: string) => void,
    opts?: { calendar?: unknown; language?: string; scope?: 'occurrence' | 'thisAndFuture' | 'series' },
  ) => void;
};

const de = i18n.getFixedT('de') as unknown as (key: string, values?: Record<string, unknown>) => string;

/** The buttons of the n-th native alert, by their text. */
const buttons = (n = 0): Button[] => alert.mock.calls[n][2] as Button[];
const press = (n: number, text: string) => {
  const button = buttons(n).find((b) => b.text === text);
  if (!button) throw new Error(`no button "${text}" in ${buttons(n).map((b) => b.text).join(', ')}`);
  button.onPress?.();
};

/** An occurrence of a series one organizes, with a guest, on a calendar that
 *  schedules and lets the organizer choose whether guests hear of it. */
const OCCURRENCE = {
  id: 'ev-1',
  series_id: 'ev-1',
  occurrence_start: '2026-12-14T09:00:00.000Z',
  calendar_id: 'cal-1',
  title: 'Teamrunde',
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY' },
  attendees: ['gast@example.org'],
  reminders: [],
};
const SCHEDULING = { id: 'cal-1', supports_scheduling: true, always_notifies_attendees: false };
const PLAIN = { id: 'cal-1', supports_scheduling: false };

beforeEach(() => {
  alert.mockReset();
  platform.OS = 'ios';
  Object.values(sends).forEach((fn) => fn.mockClear());
  facts.changes = [];
  facts.meeting = null;
  facts.ofDate = null;
});

describe('the scope question', () => {
  it('is a native alert on iOS, Cancel first, each option its own run', async () => {
    const { showEventScopeDialog } = (await import(/* @vite-ignore */ SCOPE)) as ScopeModule;
    const occurrence = vi.fn();
    const series = vi.fn();
    showEventScopeDialog({
      title: 'Serie',
      message: 'Welcher Teil?',
      cancelLabel: 'Abbrechen',
      options: [
        { key: 'occurrence', label: 'Nur diesen Termin', run: occurrence },
        { key: 'series', label: 'Ganze Serie', destructive: true, run: series },
      ],
    });
    expect(alert).toHaveBeenCalledTimes(1);
    expect(buttons().map((b) => [b.text, b.style])).toEqual([
      ['Abbrechen', 'cancel'],
      ['Nur diesen Termin', 'default'],
      ['Ganze Serie', 'destructive'],
    ]);
    // Cancel runs nothing.
    press(0, 'Abbrechen');
    expect(occurrence).not.toHaveBeenCalled();
    expect(series).not.toHaveBeenCalled();
    press(0, 'Nur diesen Termin');
    expect(occurrence).toHaveBeenCalledTimes(1);
    expect(series).not.toHaveBeenCalled();
  });

  it("stays the app's own dialog on Android", async () => {
    platform.OS = 'android';
    const { showEventScopeDialog, registerEventScopeDialog } = (await import(
      /* @vite-ignore */ SCOPE
    )) as ScopeModule;
    const host = vi.fn();
    const off = registerEventScopeDialog(host);
    showEventScopeDialog({ title: 'Serie', cancelLabel: 'Abbrechen', options: [] });
    off();
    expect(alert).not.toHaveBeenCalled();
    expect(host).toHaveBeenCalledTimes(1);
  });
});

describe('deleting an event', () => {
  it('says of a deletion that waits when it goes', async () => {
    const event = anEvent();
    facts.changes = [aChange({ kind: 'delete_event' })];
    sends.deleteEventByUser.mockResolvedValueOnce({ ...event, pending: 'deleting' });
    const { confirmDeleteEvent } = (await import(/* @vite-ignore */ DELETE)) as DeleteModule;
    const said = vi.fn();
    const remove = () => {
      confirmDeleteEvent(event, de, said, vi.fn(), { calendar: PLAIN, language: 'de' });
      press(alert.mock.calls.length - 1, 'Löschen');
    };
    remove();
    await vi.waitFor(() => expect(said).toHaveBeenCalledTimes(1));
    expect(sends.deleteEventByUser.mock.calls[0][3]).toEqual({
      mayWait: true,
      withMeeting: false,
    });
    remove();
    await vi.waitFor(() => expect(said).toHaveBeenCalledTimes(2));
    expect(said.mock.calls).toEqual([
      ['„Zahnarzt“ wird gelöscht, sobald Google antwortet.'],
      [de('dialogs.event.deleted', { title: 'Zahnarzt' })],
    ]);
  });
});

describe('deleting an event with a meeting (S5)', () => {
  const MEETING = { service: 'Webex', preselected: true, tellsGuests: false, more: 0 };

  it('asks last whether the meeting goes too, and a cancel deletes nothing', async () => {
    facts.meeting = MEETING;
    const { confirmDeleteEvent } = (await import(/* @vite-ignore */ DELETE)) as DeleteModule;
    confirmDeleteEvent(anEvent(), de, vi.fn(), vi.fn(), { calendar: PLAIN, language: 'de' });
    press(0, 'Löschen');
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(2));
    expect(alert.mock.calls[1].slice(0, 2)).toEqual([
      'Meeting auch löschen?',
      'Aperio hat für „Zahnarzt" ein Webex-Meeting erzeugt. Soll es mit gelöscht werden?',
    ]);
    expect(buttons(1).map((b) => [b.text, b.style])).toEqual([
      ['Abbrechen', 'cancel'],
      ['Meeting behalten', undefined],
      ['Meeting auch löschen', 'destructive'],
    ]);
    press(1, 'Abbrechen');
    expect(sends.deleteEventByUser).not.toHaveBeenCalled();
    press(1, 'Meeting behalten');
    press(1, 'Meeting auch löschen');
    expect(sends.deleteEventByUser.mock.calls.map((call) => call[3])).toEqual([
      { mayWait: true, withMeeting: false },
      { mayWait: true, withMeeting: true },
    ]);
  });

  it('asks it of this and all following, and of one date only for its own meeting', async () => {
    facts.meeting = MEETING;
    const { confirmDeleteEvent } = (await import(/* @vite-ignore */ DELETE)) as DeleteModule;
    const plain = { ...OCCURRENCE, attendees: [] };
    confirmDeleteEvent(plain, de, vi.fn(), vi.fn(), { calendar: PLAIN, language: 'de' });
    press(0, 'Diesen und alle folgenden');
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(2));
    press(1, 'Meeting auch löschen');
    await vi.waitFor(() => expect(sends.deleteThisAndFuture).toHaveBeenCalledTimes(1));
    expect(sends.deleteThisAndFuture.mock.calls[0].slice(2)).toEqual([false, true]);
    press(0, 'Nur diesen Termin');
    await vi.waitFor(() => expect(sends.skipOccurrenceByUser).toHaveBeenCalledTimes(1));
    expect(alert).toHaveBeenCalledTimes(2);
    facts.ofDate = MEETING;
    press(0, 'Nur diesen Termin');
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(3));
    press(2, 'Meeting auch löschen');
    expect(sends.skipOccurrenceByUser.mock.calls.map((call) => call[5])).toEqual([
      { mayWait: true, withMeeting: false },
      { mayWait: true, withMeeting: true },
    ]);
  });
});

describe('deleting an occurrence', () => {
  it('says of a deletion that waits that only this one goes', async () => {
    const id = 'event-1::rid::2026-12-24T08:30:00Z';
    facts.changes = [aChange({ kind: 'delete_event', item_id: id })];
    sends.skipOccurrenceByUser.mockResolvedValueOnce(anEvent({ id, pending: 'deleting' }));
    const { confirmDeleteEvent } = (await import(/* @vite-ignore */ DELETE)) as DeleteModule;
    const said = vi.fn();
    const plain = { ...OCCURRENCE, attendees: [] };
    confirmDeleteEvent(plain, de, said, vi.fn(), { calendar: PLAIN, language: 'de' });
    press(0, 'Nur diesen Termin');
    await vi.waitFor(() => expect(said).toHaveBeenCalledTimes(1));
    expect(sends.skipOccurrenceByUser.mock.calls[0][5]).toEqual({
      mayWait: true,
      withMeeting: false,
    });
    expect(said).toHaveBeenCalledWith(
      'Dieser Einzeltermin von „Zahnarzt“ wird gelöscht, sobald Google antwortet.',
    );
  });

  it("asks an organizer the scope, then whether to notify, and cancels for the guests on yes", async () => {
    const { confirmDeleteEvent } = (await import(/* @vite-ignore */ DELETE)) as DeleteModule;
    confirmDeleteEvent(OCCURRENCE, de, vi.fn(), vi.fn(), { calendar: SCHEDULING, language: 'de' });
    // First the scope: no notify choice in it any more.
    expect(buttons(0).map((b) => b.text)).toEqual([
      'Abbrechen',
      'Nur diesen Termin',
      'Diesen und alle folgenden',
      'Ganze Serie',
    ]);
    press(0, 'Nur diesen Termin');
    // Then the notify question, three buttons, which fits Android too.
    expect(alert.mock.calls[1][0]).toBe('Besprechung absagen?');
    expect(buttons(1).map((b) => b.text)).toEqual([
      'Abbrechen',
      'Ohne Benachrichtigung entfernen',
      'Diesen Einzeltermin absagen & Teilnehmer benachrichtigen',
    ]);
    press(1, 'Diesen Einzeltermin absagen & Teilnehmer benachrichtigen');
    await vi.waitFor(() => expect(sends.skipOccurrenceByUser).toHaveBeenCalledTimes(1));
    expect(sends.skipOccurrenceByUser.mock.calls[0][3]).toBe(true);
  });

  it("takes the editor's scope: an organizer is only asked whether to notify", async () => {
    const { confirmDeleteEvent } = (await import(/* @vite-ignore */ DELETE)) as DeleteModule;
    confirmDeleteEvent(OCCURRENCE, de, vi.fn(), vi.fn(), {
      calendar: SCHEDULING,
      language: 'de',
      scope: 'thisAndFuture',
    });
    expect(alert).toHaveBeenCalledTimes(1);
    expect(buttons(0).map((b) => b.text)).toEqual([
      'Abbrechen',
      'Ohne Benachrichtigung entfernen',
      'Diesen und alle folgenden absagen & benachrichtigen',
    ]);
    press(0, 'Ohne Benachrichtigung entfernen');
    await vi.waitFor(() => expect(sends.deleteThisAndFuture).toHaveBeenCalledTimes(1));
    expect(sends.deleteThisAndFuture.mock.calls[0][2]).toBe(false);
  });

  it("takes the editor's scope: anyone else confirms that scope's delete", async () => {
    const { confirmDeleteEvent } = (await import(/* @vite-ignore */ DELETE)) as DeleteModule;
    confirmDeleteEvent(OCCURRENCE, de, vi.fn(), vi.fn(), {
      calendar: PLAIN,
      language: 'de',
      scope: 'occurrence',
    });
    expect(alert).toHaveBeenCalledTimes(1);
    expect(alert.mock.calls[0][1]).toMatch(/Anwenden auf: Nur diesen Termin\./);
    expect(buttons(0).map((b) => b.text)).toEqual(['Abbrechen', 'Löschen']);
    press(0, 'Löschen');
    await vi.waitFor(() => expect(sends.skipOccurrenceByUser).toHaveBeenCalledTimes(1));
    expect(sends.skipOccurrenceByUser.mock.calls[0][3]).toBe(false);
  });
});
