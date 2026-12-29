import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * "Send the invitation now?" (DESIGN-invitation-file.md, E2, E9, E11): the
 * file goes to the mail program with the answers addressed to "Reply to",
 * which opens with the calendar's setting or its account's address, and the
 * address used is offered again next time.
 */

const { invokeMock, prefs, said, answer } = vi.hoisted(() => {
  const prefs: Record<string, string> = {};
  const said: string[] = [];
  const answer: {
    sent: unknown;
    held?: Promise<unknown>;
    series?: unknown;
    plan: unknown[];
    planFails: number;
    /** What the send rejects with, where it fails. */
    fails?: unknown;
  } = {
    sent: { kind: 'handed' },
    plan: [],
    planFails: 0,
  };
  // A mail to all, for the whole appointment, but for what a test says of it.
  const asPlanned = (mails: unknown[]) =>
    mails.map((mail) => ({
      ...{ recipients: [], occurrences: [], cancel: false, left_out: [] },
      ...(mail as object),
    }));
  // One mail, as the host answers for a meeting without guests of single
  // occurrences; a list stands as it is.
  const asMails = (sent: unknown) => asPlanned(Array.isArray(sent) ? sent : [{ sent }]);
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    // The dialog's calendar is asked, each account's suggestion is what it
    // noted or asked (stage 1b-1b-5a); both are this one address here.
    if (command === 'calendar_current_user_email' || command === 'own_address_suggestion') {
      return Promise.resolve('me@example.com');
    }
    if (command === 'get_user_pref') {
      return Promise.resolve(prefs[(payload as { key: string }).key] ?? null);
    }
    if (command === 'set_user_pref') {
      const { key, value } = payload as { key: string; value: string };
      prefs[key] = value;
      return Promise.resolve();
    }
    if (command === 'send_invitation_mail') {
      if (answer.fails !== undefined) return Promise.reject(answer.fails);
      return (answer.held ?? Promise.resolve(answer.sent)).then(asMails);
    }
    if (command === 'invitation_mail_plan') {
      if (answer.planFails > 0) {
        answer.planFails -= 1;
        return Promise.reject(new Error('offline'));
      }
      return Promise.resolve(asPlanned(answer.plan));
    }
    if (command === 'get_event_by_id') return Promise.resolve(answer.series ?? null);
    return Promise.resolve([]);
  });
  return { invokeMock, prefs, said, answer };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDAR = { id: 'cal-ex', name: 'Exchange', account_id: 'acc-ex' } as unknown as Calendar;
const STORE = {
  calendars: [CALENDAR] as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-ex']),
};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => said.push(text),
}));

const MEETING = {
  id: 'S:IID|CK',
  calendar_id: 'cal-ex',
  title: 'Planning',
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  all_day: false,
  attendees: ['Ana <ana@example.org>'],
  invites_by_file: true,
  ical_uid: 'plan-1@aperio',
} as unknown as CalendarEvent;

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  said.length = 0;
  answer.sent = { kind: 'handed' };
  answer.held = undefined;
  answer.series = undefined;
  answer.plan = [];
  answer.planFails = 0;
  answer.fails = undefined;
  for (const key of Object.keys(prefs)) delete prefs[key];
});

async function open(offer: 'invite' | 'update' | 'menu' = 'invite') {
  const { SendInvitationDialog } = await import('./SendInvitationDialog');
  const onClose = vi.fn();
  render(<SendInvitationDialog isOpen onClose={onClose} event={MEETING} offer={offer} />);
  const field = (await screen.findByRole('combobox', {
    name: /antworten an|reply to/i,
  })) as HTMLInputElement;
  return { field, onClose };
}

const sendButton = () => screen.getByRole('button', { name: /^verschicken$|^send$/i });
const sentWith = () =>
  invokeMock.mock.calls.filter((call) => call[0] === 'send_invitation_mail').pop()?.[1] as
    | { replyTo: string; subject: string; event: CalendarEvent }
    | undefined;

describe('SendInvitationDialog → mails of their own (Toni, 2026-11-29)', () => {
  it('names a guest of a single occurrence before sending, and says each mail', async () => {
    answer.plan = [
      { recipients: [{ name: 'Ana', address: 'ana@example.org' }], occurrences: [] },
      {
        recipients: [{ name: null, address: 'bo@example.org' }],
        // Moved from the 21st to the 22nd: named where it is now.
        occurrences: [
          { slot: '2026-12-21T09:00:00Z', start: '2026-12-22T09:00:00Z', all_day: false },
        ],
      },
    ];
    const { field, onClose } = await open('update');
    await waitFor(() =>
      expect(document.body.textContent).toMatch(
        /Dazu eine eigene Aktualisierung an bo@example\.org, nur für den Termin am 22\. Dezember/,
      ),
    );
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    answer.sent = [
      { recipients: [{ name: 'Ana', address: 'ana@example.org' }], occurrences: [], sent: { kind: 'handed' } },
      {
        recipients: [{ name: null, address: 'bo@example.org' }],
        occurrences: [
          { slot: '2026-12-21T09:00:00Z', start: '2026-12-22T09:00:00Z', all_day: false },
        ],
        sent: { kind: 'abandoned' },
      },
    ];
    // The first press names them and sends nothing: the button was read
    // before the plan was there (review round 1).
    fireEvent.click(sendButton());
    await waitFor(() => expect(said.at(-1)).toMatch(/Drück noch einmal „Verschicken“/));
    expect(invokeMock.mock.calls.some((call) => call[0] === 'send_invitation_mail')).toBe(false);
    fireEvent.click(sendButton());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    // The clock time is the device's; CI runs in UTC, New York and Auckland,
    // where 09:00 UTC is still the 22nd.
    expect(said.at(-1)).toMatch(
      new RegExp(
        '^Die Einladung ist an dein Mailprogramm übergeben\\. ' +
          'An bo@example\\.org, für den Termin am 22\\. Dezember 2026 um \\d{2}:00: ' +
          'Die Mail wurde nicht verschickt\\.$',
      ),
    );
  });

  it('plans again on Send where the plan failed on open, and names them first', async () => {
    // Review round 2: a failed plan let the own mails go out unnamed.
    answer.planFails = 1;
    answer.plan = [
      { recipients: [{ name: 'Ana', address: 'ana@example.org' }], occurrences: [] },
      {
        recipients: [{ name: null, address: 'bo@example.org' }],
        occurrences: [
          { slot: '2026-12-21T09:00:00Z', start: '2026-12-21T09:00:00Z', all_day: false },
        ],
      },
    ];
    const { field } = await open('update');
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    await waitFor(() => expect(said.at(-1)).toMatch(/bo@example\.org.*Drück noch einmal/));
    expect(invokeMock.mock.calls.some((call) => call[0] === 'send_invitation_mail')).toBe(false);
  });

  it('cancels one occurrence, to its guests, from the series', async () => {
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    const onClose = vi.fn();
    // Moved from the 21st, 09:00 to the 22nd: named where it is now.
    const row = {
      ...MEETING,
      start: '2026-12-22T09:00:00.000Z',
      end: '2026-12-22T10:00:00.000Z',
      attendees: ['Ana <ana@example.org>', 'carl@example.org'],
    } as CalendarEvent;
    render(
      <SendInvitationDialog
        isOpen
        onClose={onClose}
        event={MEETING}
        offer="cancel"
        occurrence={{ slot: '2026-12-21T09:00:00Z', row }}
      />,
    );
    expect(document.body.textContent).toMatch(
      /„Planning“ am 22\. Dezember 2026 um \d{2}:00 ist abgesagt\. Den 2 Teilnehmern eine Absage verschicken\?/,
    );
    const field = (await screen.findByRole('combobox', { name: /antworten an/i })) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(screen.getByRole('button', { name: 'Absage verschicken' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const sent = sentWith() as unknown as {
      event: CalendarEvent;
      cancel: boolean;
      occurrence: { slot: string; row: CalendarEvent };
    };
    expect(sent.cancel).toBe(true);
    expect(sent.event.id).toBe(MEETING.id);
    expect(sent.occurrence).toEqual({ slot: '2026-12-21T09:00:00Z', row });
    // No plan for a cancellation: it goes to whom it names.
    expect(invokeMock.mock.calls.some((call) => call[0] === 'invitation_mail_plan')).toBe(false);
  });
});

describe('SendInvitationDialog → the rest of a series invited by file (2026-11-30)', () => {
  it('cancels a deleted series to the guests of its changed occurrences too, in the same send', async () => {
    const slot = '2026-12-21T09:00:00Z';
    const occurrence = { slot, start: slot, all_day: false };
    answer.plan = [
      { recipients: [{ name: 'Ana', address: 'ana@example.org' }], occurrences: [], cancel: true },
      {
        recipients: [{ name: null, address: 'carl@example.org' }],
        occurrences: [occurrence],
        cancel: true,
      },
    ];
    answer.sent = [
      {
        recipients: [{ name: 'Ana', address: 'ana@example.org' }],
        occurrences: [],
        cancel: true,
        sent: { kind: 'handed' },
      },
      {
        recipients: [{ name: null, address: 'carl@example.org' }],
        occurrences: [occurrence],
        cancel: true,
        sent: { kind: 'handed' },
      },
    ];
    const gone = [
      { ...MEETING, id: `S:IID|CK::rid::${slot}`, attendees: ['carl@example.org'] },
    ] as CalendarEvent[];
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    const onClose = vi.fn();
    render(
      <SendInvitationDialog isOpen onClose={onClose} event={MEETING} offer="cancel" gone={gone} />,
    );
    await waitFor(() =>
      expect(document.body.textContent).toMatch(
        /Dazu eine eigene Absage an carl@example\.org, nur für den Termin am 21\. Dezember 2026/,
      ),
    );
    const planned = invokeMock.mock.calls.find((call) => call[0] === 'invitation_mail_plan')?.[1] as {
      cancel: boolean;
      gone: CalendarEvent[];
    };
    expect(planned.cancel).toBe(true);
    expect(planned.gone).toEqual(gone);
    const field = (await screen.findByRole('combobox', { name: /antworten an/i })) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    // The first press names them, and the button as it is called; the
    // second sends.
    fireEvent.click(screen.getByRole('button', { name: 'Absage verschicken' }));
    await waitFor(() => expect(said.at(-1)).toMatch(/Dazu eine eigene Absage an carl@example\.org/));
    expect(said.at(-1)).toMatch(/Drück noch einmal „Absage verschicken“/);
    expect(sentWith()).toBeUndefined();
    fireEvent.click(screen.getByRole('button', { name: 'Absage verschicken' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect((sentWith() as unknown as { gone: CalendarEvent[] }).gone).toEqual(gone);
    expect(said.at(-1)).toMatch(
      /^Die Absage ist an dein Mailprogramm übergeben\. An carl@example\.org, für den Termin am 21\. Dezember 2026 um \d{2}:00: Die Absage ist an dein Mailprogramm übergeben\.$/,
    );
  });

  it('says when the changed occurrences could not be read before the delete', async () => {
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    render(
      <SendInvitationDialog isOpen onClose={vi.fn()} event={MEETING} offer="cancel" goneUnread />,
    );
    const button = await screen.findByRole('button', { name: 'Absage verschicken' });
    // Part of the sentence the focused button is described by.
    const message = document.getElementById(button.getAttribute('aria-describedby') ?? '');
    expect(message?.textContent).toMatch(
      /ist gelöscht\. .* Die geänderten einzelnen Termine der Serie ließen sich nicht lesen\. Wer nur zu einem davon eingeladen war, bekommt mit diesem Versand keine Absage\.$/,
    );
  });

  it('names a series of their own for a guest taken off an occurrence (Toni: "Eigene Serienfassung")', async () => {
    const slot = '2026-12-21T09:00:00Z';
    const occurrence = { slot, start: slot, all_day: false };
    answer.plan = [
      { recipients: [{ name: 'Ana', address: 'ana@example.org' }], occurrences: [], left_out: [] },
      {
        recipients: [{ name: 'Bo', address: 'bo@example.org' }],
        occurrences: [],
        left_out: [occurrence],
      },
    ];
    await open('update');
    await waitFor(() =>
      expect(document.body.textContent).toMatch(
        /Bo bekommt eine eigene Fassung der Serie, ohne den Termin am 21\. Dezember 2026/,
      ),
    );
  });

  it('says one mail as one: a series without a date for everyone (review round 3)', async () => {
    const slot = '2026-12-21T09:00:00Z';
    answer.plan = [
      {
        recipients: [{ name: 'Ana', address: 'ana@example.org' }],
        occurrences: [],
        left_out: [{ slot, start: slot, all_day: false }],
      },
    ];
    const { field } = await open('update');
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    await waitFor(() =>
      expect(document.body.textContent).toMatch(/Die Serie geht ohne den Termin am 21\. Dezember 2026/),
    );
    fireEvent.click(sendButton());
    await waitFor(() => expect(said.at(-1)).toMatch(/Die Serie geht ohne den Termin am 21\. Dezember 2026/));
    expect(said.at(-1)).toMatch(/Drück noch einmal „Verschicken“, um zu verschicken\.$/);
    expect(said.at(-1)).not.toMatch(/nacheinander/);
    expect(sentWith()).toBeUndefined();
    fireEvent.click(sendButton());
    await waitFor(() => expect(sentWith()).toBeDefined());
  });

  it("counts the series' guests the update of an occurrence goes to, and says it again if it changed", async () => {
    // The occurrence keeps a guest list of its own; the mail goes to the
    // series' three guests.
    const occurrence = {
      ...MEETING,
      id: 'S:IID|CK::rid::2026-12-21T09:00:00Z',
      attendees: ['Ana <ana@example.org>'],
    } as CalendarEvent;
    answer.series = {
      ...MEETING,
      attendees: ['Ana <ana@example.org>', 'bo@example.org', 'dora@example.org'],
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
    };
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    const onClose = vi.fn();
    render(<SendInvitationDialog isOpen onClose={onClose} event={occurrence} offer="update" />);
    await waitFor(() =>
      expect(document.body.textContent).toMatch(
        /Aktualisierung zu „Planning“ jetzt an 3 Teilnehmer verschicken\?/,
      ),
    );
    const field = (await screen.findByRole('combobox', { name: /antworten an/i })) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    await waitFor(() =>
      expect(said.at(-1)).toBe(
        'Aktualisierung zu „Planning“ jetzt an 3 Teilnehmer verschicken? ' +
          'Drück noch einmal „Verschicken“, um zu verschicken.',
      ),
    );
    expect(sentWith()).toBeUndefined();
    fireEvent.click(sendButton());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('cancels one occurrence to a guest taken off it alone, under its series', async () => {
    const slot = '2026-12-21T09:00:00Z';
    const occurrence = { ...MEETING, id: `S:IID|CK::rid::${slot}` } as CalendarEvent;
    const row = { ...occurrence, attendees: ['bo@example.org'] } as CalendarEvent;
    answer.series = MEETING;
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    const onClose = vi.fn();
    render(
      <SendInvitationDialog
        isOpen
        onClose={onClose}
        event={occurrence}
        offer="cancel"
        to={['bo@example.org']}
        occurrence={{ slot, row }}
      />,
    );
    expect(document.body.textContent).toMatch(
      /Ein Teilnehmer ist nicht mehr zu „Planning“ am 14\. Dezember 2026 um \d{2}:00 eingeladen\. Ihm eine Absage für diesen Termin verschicken\?/,
    );
    const field = (await screen.findByRole('combobox', { name: /antworten an/i })) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(screen.getByRole('button', { name: 'Absage verschicken' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const sent = sentWith() as unknown as { event: CalendarEvent; occurrence: { row: CalendarEvent } };
    expect(sent.event.id).toBe(MEETING.id);
    expect(sent.occurrence.row.attendees).toEqual(['bo@example.org']);
  });
});

describe('SendInvitationDialog', () => {
  it('sends a cancellation to the removed guests only, from the row it was offered with', async () => {
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    const onClose = vi.fn();
    const occurrence = { ...MEETING, id: 'S:IID|CK::rid::2026-12-21T09:00:00Z' } as CalendarEvent;
    render(
      <SendInvitationDialog
        isOpen
        onClose={onClose}
        event={occurrence}
        offer="cancel"
        to={['bo@example.org']}
      />,
    );
    expect(
      screen.getByText(
        'Ein Teilnehmer ist nicht mehr zu „Planning“ eingeladen. Ihm eine Absage verschicken?',
      ),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Nicht verschicken' })).toBeTruthy();
    const field = (await screen.findByRole('combobox', {
      name: /antworten an/i,
    })) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(screen.getByRole('button', { name: 'Absage verschicken' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const sent = sentWith() as unknown as {
      event: CalendarEvent;
      to: string[];
      cancel: boolean;
    };
    expect(sent.cancel).toBe(true);
    expect(sent.to).toEqual(['bo@example.org']);
    // Not looked up as its series: a deleted meeting cannot be read again.
    expect(sent.event.id).toBe(occurrence.id);
    expect(invokeMock.mock.calls.some((call) => call[0] === 'get_event_by_id')).toBe(false);
    expect(said).toContain('Die Absage ist an dein Mailprogramm übergeben.');
  });

  it('never sends an occurrence as itself when its series cannot be read', async () => {
    // Review round 6: the guests' calendars would make the whole series
    // this one appointment.
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    const occurrence = { ...MEETING, id: 'S:IID|CK::rid::2026-12-21T09:00:00Z' } as CalendarEvent;
    render(<SendInvitationDialog isOpen onClose={vi.fn()} event={occurrence} offer="update" />);
    const field = (await screen.findByRole('combobox', {
      name: /antworten an/i,
    })) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/planning/i));
    expect(invokeMock.mock.calls.some((call) => call[0] === 'send_invitation_mail')).toBe(false);
  });

  it('sends a saved series as offered, not as the cache still holds it', async () => {
    // Review round 8: the cache keeps the row from before an in-place save,
    // so reading the series again sent the old guests.
    const saved = {
      ...MEETING,
      attendees: ['Ana <ana@example.org>', 'carl@example.org'],
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: ['2026-12-21T09:00:00Z'] },
      tzid: null,
    } as unknown as CalendarEvent;
    answer.series = { ...saved, attendees: ['Ana <ana@example.org>'] };
    const { SendInvitationDialog } = await import('./SendInvitationDialog');
    render(<SendInvitationDialog isOpen onClose={vi.fn()} event={saved} offer="update" />);
    const field = (await screen.findByRole('combobox', {
      name: /antworten an/i,
    })) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    await waitFor(() => expect(sentWith()).toBeTruthy());
    expect(sentWith()?.event.attendees).toEqual(['Ana <ana@example.org>', 'carl@example.org']);
    expect(invokeMock.mock.calls.some((call) => call[0] === 'get_event_by_id')).toBe(false);
  });

  it('asks, with the account’s address for the answers, and hands the file over', async () => {
    const { field, onClose } = await open();
    expect(screen.getByText(/einladung zu „planning“ jetzt an einen teilnehmer/i)).toBeTruthy();
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(sentWith()?.replyTo).toBe('me@example.com');
    expect(sentWith()?.subject).toBe('Planning');
    expect(sentWith()?.event.ical_uid).toBe('plan-1@aperio');
    expect(said).toContain('Die Einladung ist an dein Mailprogramm übergeben.');
    // Offered again next time, on every device.
    expect(JSON.parse(prefs['invitations.replyAddresses'])).toEqual(['me@example.com']);
  });

  it('opens with the calendar’s own reply address, changeable for this mail', async () => {
    prefs['calendar.cal-ex.replyTo'] = 'team@example.com';
    const { field } = await open('update');
    expect(screen.getByText(/aktualisierung zu „planning“/i)).toBeTruthy();
    await waitFor(() => expect(field.value).toBe('team@example.com'));
    fireEvent.change(field, { target: { value: 'special@example.com' } });
    fireEvent.click(sendButton());
    await waitFor(() => expect(sentWith()?.replyTo).toBe('special@example.com'));
    // The calendar's setting stays as it was.
    expect(prefs['calendar.cal-ex.replyTo']).toBe('team@example.com');
  });

  it('says where the file is when no mail program took it', async () => {
    answer.sent = { kind: 'saved', path: 'C:/Users/x/Downloads/Planning.ics' };
    const { onClose } = await open('menu');
    await waitFor(() =>
      expect(
        (screen.getByRole('combobox', { name: /antworten an/i }) as HTMLInputElement).value,
      ).toBe('me@example.com'),
    );
    fireEvent.click(sendButton());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(said.join(' ')).toMatch(/C:\/Users\/x\/Downloads\/Planning\.ics/);
  });

  it('closes nothing when the mail program answers after the dialog was left', async () => {
    // Review round 1, finding 10: Outlook holds the hand-off open until its
    // compose window closes.
    let finish: (value: unknown) => void = () => {};
    answer.held = new Promise((resolve) => {
      finish = resolve;
    });
    const { field, onClose } = await open();
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    await waitFor(() => expect(sentWith()).toBeDefined());
    fireEvent.click(screen.getByRole('button', { name: /^später$|^later$/i }));
    expect(onClose).toHaveBeenCalledTimes(1);
    // The late answer, and what the dialog still does with it, inside act.
    await act(async () => {
      finish({ kind: 'handed' });
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('says why a send failed in words, and to try again later when the provider is busy', async () => {
    // Stage 2-3c: through the shared sentence, as a meeting's (decisions 272, 273).
    answer.fails = coreError(Facts.busy());
    const { field, onClose } = await open();
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Die Einladung konnte nicht verschickt werden: der Anbieter ist gerade ausgelastet. ' +
        'Versuche es später noch einmal.',
    );
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says a file it could not save in its own words, without the code', async () => {
    answer.fails = { code: 'invitation_file', message: 'could not save C:/x/Planning.ics: denied' };
    const { field } = await open();
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.click(sendButton());
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Die Einladung konnte nicht verschickt werden: could not save C:/x/Planning.ics: denied',
    );
  });

  it('refuses an answer address that is not one, and sends nothing', async () => {
    const { field, onClose } = await open();
    await waitFor(() => expect(field.value).toBe('me@example.com'));
    fireEvent.change(field, { target: { value: 'me at example' } });
    fireEvent.click(sendButton());
    expect((await screen.findByRole('alert')).textContent).toMatch(/mail-adresse/i);
    expect(sentWith()).toBeUndefined();
    expect(onClose).not.toHaveBeenCalled();
  });
});
