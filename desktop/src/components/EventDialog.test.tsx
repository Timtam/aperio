import { cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { CalendarEvent } from '../api/types';
import { button, field, settled, showEditor } from '../testing/eventDialog';
import {
  aCalendar,
  aForm,
  aMonday,
  anEditor,
  aNew,
  BERLIN,
  stored,
  WEEKLY,
} from '@aperio/shared/testing/eventForm';
import { words } from '@aperio/shared/testing/removals';

/**
 * The editor of an event on the page: its fields in their order, by their names, with what
 * the core says of them; what is only read, as fields a screen reader reaches; and the focus,
 * which stays in the form whatever becomes of a field. What is shown when is tested in
 * `cal_core::event_form`.
 */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  /** Earlier events that begin as the title does. */
  earlier: [] as unknown[],
  /** What is shown of the answers to its invitation. */
  answers: null as unknown,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));

beforeEach(() => {
  h.earlier = [];
  h.answers = null;
  h.invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === 'earlier_events') return h.earlier;
    if (command === 'event_answers') return h.answers;
    if (command === 'answer_invitation') return { said: words('Zugesagt.'), stands: 'whole' };
    return ['list_accounts', 'guest_offers'].includes(command) ? [] : null;
  });
});
afterEach(() => {
  document.body.innerHTML = '';
});

const SLOT = '2026-11-23T08:00:00Z';
const SERIES = aMonday({
  id: 'series',
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] } as CalendarEvent['recurrence'],
});
/** One of its occurrences, with how much of the series is meant said in the form. */
const OCCURRENCE = { slot: SLOT, series: SERIES };

/** What can be reached in the form, by name, in its order. */
function stops(): string[] {
  const form = document.querySelector('form')!;
  const all = form.querySelectorAll<HTMLElement>('input, select, textarea, button, [tabindex="0"]');
  return [...all].map((at) => {
    const { labels } = at as HTMLInputElement;
    return at.getAttribute('aria-label') ?? labels?.[0]?.textContent ?? at.textContent ?? '';
  });
}

describe('the fields of an event', () => {
  it('stand in the order they are filled out, with the focus on the first', async () => {
    await showEditor(aNew({ attendees: [] }));
    expect(screen.getByRole('dialog')).toHaveAccessibleName('Neuer Termin');
    expect(document.activeElement).toBe(screen.getByRole('combobox', { name: 'Titel' }));
    const inOrder = [
      'Titel',
      'Kalender',
      'Ganztägig',
      'Startdatum',
      'Startzeit',
      'Zeitzone Beginn: ',
      'Enddatum',
      'Endzeit',
      'Zeitzone Ende: ',
      'Ort',
      'Beschreibung',
      'Farb-Label',
      'Wiederholung',
      'Abbrechen',
      'Anlegen',
    ];
    const found = stops();
    const places = inOrder.map((name) => found.findIndex((stop) => stop.startsWith(name)));
    expect(places, found.join(' | ')).not.toContain(-1);
    expect(places).toEqual([...places].sort((one, other) => one - other));
  });

  it('change with what is chosen, as the core has it', async () => {
    const editor = aNew();
    await showEditor(editor);
    fireEvent.change(field('Startzeit'), { target: { value: '11:00' } });
    expect(field('Endzeit').value).toBe('12:00');
    fireEvent.click(field('Ganztägig'));
    expect(screen.queryByLabelText('Startzeit')).toBeNull();
    expect(screen.queryByRole('button', { name: /^Zeitzone/ })).toBeNull();
    expect(editor.form.read().form.times.start.time).toBe('11:00');
  });

  it('keep what is typed while the editor is not on the page', async () => {
    // Another dialog on top of it takes it off there.
    const editor = aNew();
    await showEditor(editor);
    fireEvent.change(field('Ort'), { target: { value: 'Raum 4' } });
    cleanup();
    await showEditor(editor);
    expect(field('Ort').value).toBe('Raum 4');
  });

  it('have the description called by its name alone', async () => {
    await showEditor(aNew());
    expect(field('Beschreibung')).toHaveAccessibleName('Beschreibung');
  });

  it('say under a time that its clock skips it', async () => {
    await showEditor(aNew());
    fireEvent.change(field('Startdatum'), { target: { value: '2027-03-28' } });
    fireEvent.change(field('Startzeit'), { target: { value: '02:30' } });
    const why = screen.getByText(/^02:30 gibt es am 28\. März 2027 in Berlin nicht/);
    expect(field('Startzeit')).toHaveAttribute('aria-describedby', why.id);
    expect(field('Startzeit')).toHaveAttribute('aria-invalid', 'true');
    fireEvent.change(field('Startzeit'), { target: { value: '03:30' } });
    expect(field('Startzeit')).not.toHaveAttribute('aria-describedby');
  });

  it('are preceded by what is still to be done with the event', async () => {
    await showEditor(anEditor(aMonday({ pending: 'deleting' })));
    const note = screen.getByLabelText(/^Du hast diesen Termin gelöscht\. .* bleibt er bestehen\.$/);
    expect(note).toHaveAttribute('tabindex', '0');
    expect(document.querySelector('form')!.firstElementChild).toBe(note);
  });
});

describe('the answers to an invitation', () => {
  const [accept, given] = [words('Zusagen')[0], words('Deine Antwort')[0]];
  const YOURS = {
    label: given,
    given: 'needs-action',
    offered: [{ answer: 'accepted', label: accept }],
  };
  const GUESTS = { label: words('Antworten der Gäste')[0], lines: words('Ada: zugesagt') };

  it('are those of the occurrence that is open: yours to give, or what your guests gave', async () => {
    h.answers = { guests: null, yours: YOURS };
    await showEditor(anEditor(aMonday(), { on: stored(aMonday(), OCCURRENCE) }));
    const asked = h.invoke.mock.calls.find(([command]) => command === 'event_answers');
    expect(asked?.[1]).toEqual({ event: aMonday(), slot: SLOT });
    const group = await screen.findByRole('group', { name: 'Deine Antwort' });
    expect(within(group).getByRole('button', { name: 'Zusagen' })).toBeInTheDocument();
    cleanup();
    h.answers = { guests: GUESTS, yours: null };
    await showEditor(anEditor(aMonday()));
    const guests = await screen.findByRole('textbox', { name: 'Antworten der Gäste' });
    expect(guests).toHaveValue('Ada: zugesagt');
    expect(guests).toHaveAttribute('aria-readonly', 'true');
    expect(screen.queryByRole('group', { name: 'Deine Antwort' })).toBeNull();
  });

  it('close it where nothing else is to be saved', async () => {
    h.answers = { guests: null, yours: YOURS };
    const accepts = async () => {
      const told = await showEditor(anEditor(aMonday(), { on: stored(aMonday(), OCCURRENCE) }));
      fireEvent.click(await screen.findByRole('button', { name: 'Zusagen' }));
      return told;
    };
    const told = await accepts();
    await waitFor(() => expect(told.closed).toBe(1));
    cleanup();
    const stays = accepts();
    fireEvent.change(field('Ort'), { target: { value: 'Raum 3' } });
    const { closed } = await stays;
    await screen.findByRole('button', { name: 'Zusagen', pressed: true });
    expect([closed, field('Ort').value]).toEqual([0, 'Raum 3']);
  });
});

describe('an earlier event with the same title', () => {
  const EARLIER = aMonday({ title: 'Zahnarzt', location: 'Marktplatz 1', calendar_id: 'cal-gone' });

  it('fills the form, and says why it does not go to the same calendar', async () => {
    h.earlier = [{ key: 'one', item: EARLIER, hint: [{ words: 'im November' }] }];
    await showEditor(aNew());
    const title = screen.getByRole('combobox', { name: 'Titel' });
    fireEvent.focus(title);
    fireEvent.change(title, { target: { value: 'Zahn' } });
    const offer = await screen.findByRole('option', { name: /Zahnarzt/ });
    fireEvent.mouseDown(offer);
    expect(field('Ort').value).toBe('Marktplatz 1');
    const calendar = screen.getByRole<HTMLSelectElement>('combobox', { name: /^Kalender/ });
    const beside = within(calendar.closest('label')!);
    const hint = beside.getByText(/Kalender/, { selector: '.form__hint' });
    expect(hint).toBeInTheDocument();
    // It is about the calendar chosen now.
    fireEvent.change(calendar, { target: { value: 'cal-1' } });
    expect(hint).not.toBeInTheDocument();
  });
});

describe('what is only read', () => {
  const INVITED = aMonday({
    description: 'Erste Zeile\nZweite Zeile',
    location: 'Raum 3',
    attendees: ['Boss <boss@example.net>', 'me@example.com'],
    organizer: 'boss@example.net',
    organized_elsewhere: true,
  });
  const ICLOUD = aCalendar({ supports_scheduling: true, invitations_reply_only: true });

  it('is said first, and every value is a field that can be reached', async () => {
    await showEditor(anEditor(INVITED, { calendars: [ICLOUD] }));
    const [hint, title] = stops();
    expect(hint).not.toBe('');
    expect(title).toBe('Titel');
    expect(field('Titel')).toHaveAttribute('readonly');
    expect(field('Kalender').value).toBe('Privat');
    expect(field('Startdatum').value).toBe('23. November 2026');
    expect(field('Startzeit').value).toBe('09:00');
    expect(field('Ort').value).toBe('Raum 3');
    // Line by line, which NVDA does not read in a field marked `readonly`.
    const description = field('Beschreibung');
    expect(description.tagName).toBe('TEXTAREA');
    expect(description).toHaveAttribute('aria-readonly', 'true');
    expect(description).not.toHaveAttribute('readonly');
    expect(screen.getByDisplayValue('Boss <boss@example.net>')).toHaveAccessibleName('Teilnehmer');
    expect(document.querySelector('form [disabled]')).toBeNull();
    // It is deleted by declining it.
    expect(button('Löschen')).toBeInTheDocument();
  });

  it('cannot be deleted where its calendar cannot be written to', async () => {
    const feed = aCalendar({ read_only: true });
    await showEditor(anEditor(aMonday(), { calendars: [feed] }));
    expect(screen.queryByRole('button', { name: 'Löschen' })).toBeNull();
    expect(stops()[0]).not.toBe('Titel');
  });

  it('says when it is here, after its end', async () => {
    const there = aMonday({ tzid: 'America/New_York', end_tzid: 'America/New_York' });
    const clock = { kind: 'zone', tzid: 'America/New_York' } as const;
    const { times } = aForm(there);
    const at = (part: typeof times.start, time: string) => ({ ...part, time });
    const form = {
      times: {
        start: at(times.start, '03:00'),
        end: at(times.end, '04:00'),
        start_clock: clock,
        end_clock: clock,
      },
    };
    await showEditor(anEditor(there, { form }));
    expect(field('Startzeit (New York)').value).toBe('03:00');
    const here = field('Auf diesem Gerät (Berlin)');
    expect(here.tagName).toBe('TEXTAREA');
    expect(here.value).toBe('Montag, 23. November, 09:00 bis 10:00');
    const found = stops();
    expect(found.indexOf('Endzeit (New York)')).toBeLessThan(
      found.indexOf('Auf diesem Gerät (Berlin)'),
    );
  });

  it('is a birthday, which only closes', async () => {
    const told = await showEditor({ birthday: aMonday({ title: 'Ada', description: '41' }) });
    expect(screen.getByRole('dialog')).toHaveAccessibleName('Geburtstag');
    expect(document.querySelector('form')).toBeNull();
    const [only] = screen.getAllByRole('button').slice(-1);
    fireEvent.click(only);
    expect(told.closed).toBe(1);
  });
});

describe('how much of a series is meant', () => {
  it('is named by the title and by a field that can be reached, where it was said before', async () => {
    const on = stored(aMonday({ id: 'series' }), { ...OCCURRENCE, is_scope_asked: true });
    await showEditor(anEditor(SERIES, { on, form: { scope: 'occurrence', repeat: WEEKLY } }));
    expect(screen.getByRole('dialog')).toHaveAccessibleName('Nur diesen Termin bearbeiten');
    expect(field('Anwenden auf').value).toBe('Nur diesen Termin');
    expect(screen.queryByRole('group', { name: 'Anwenden auf' })).toBeNull();
  });

  it('is chosen in the form otherwise, and the repeat follows', async () => {
    const on = stored(SERIES, OCCURRENCE);
    const editor = anEditor(SERIES, { on, form: { scope: 'occurrence', repeat: WEEKLY } });
    await showEditor(editor);
    const group = screen.getByRole('group', { name: 'Anwenden auf' });
    expect(within(group).getByRole('radio', { name: 'Nur diesen Termin' })).toBeChecked();
    // The rule is read here: this save does not write it.
    expect(field('Wiederholung').tagName).toBe('TEXTAREA');
    fireEvent.click(within(group).getByRole('radio', { name: 'Ganze Serie' }));
    expect(within(group).getByRole('radio', { name: 'Ganze Serie' })).toBeChecked();
    expect(field('Wiederholung').tagName).toBe('SELECT');
    expect(editor.form.read().form.scope).toBe('series');
  });
});

describe('what is said of a change', () => {
  /** Nobody chose a zone, so it is on UTC while it repeats. */
  const ON_UTC = aMonday({
    tzid: null,
    end_tzid: null,
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] } as CalendarEvent['recurrence'],
  });
  const utc = { kind: 'zone', tzid: null } as const;
  const { times } = aForm(ON_UTC);
  const form = {
    repeat: WEEKLY,
    times: {
      start: { ...times.start, time: '08:00' },
      end: { ...times.end, time: '09:00' },
      start_clock: utc,
      end_clock: utc,
    },
  };

  it('waits for the repeat to be left, and is said once', async () => {
    const told = await showEditor(anEditor(ON_UTC, { form }));
    const repeat = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Wiederholung' });
    repeat.focus();
    // Each arrow in it is a change.
    for (const value of ['', 'daily', '']) fireEvent.change(repeat, { target: { value } });
    expect(field('Startzeit').value).toBe('09:00');
    expect(told.announced).toEqual([]);
    repeat.blur();
    expect(told.announced).toHaveLength(1);
    expect(told.announced[0]).toMatch(/^Keine Wiederholung\. .* 09:00 bis 10:00\.$/);
  });

  it('is nothing where the times are back on the clock they were on', async () => {
    const told = await showEditor(anEditor(ON_UTC, { form }));
    const repeat = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Wiederholung' });
    repeat.focus();
    for (const value of ['', 'weekly']) fireEvent.change(repeat, { target: { value } });
    repeat.blur();
    expect(told.announced).toEqual([]);
  });

  it('comes with the guest it is about, in one announcement', async () => {
    const mails = aCalendar({
      supports_scheduling: true,
      always_notifies_attendees: true,
      notifier_name: 'iCloud',
    });
    const told = await showEditor(aNew({}, { calendars: [mails] }));
    const guests = screen.getByRole('combobox', { name: 'Teilnehmer' });
    fireEvent.change(guests, { target: { value: 'kim@example.net' } });
    fireEvent.keyDown(guests, { key: 'Enter' });
    await waitFor(() => expect(told.announced).toHaveLength(1));
    expect(told.announced[0]).toMatch(/^kim@example\.net hinzugefügt\. .*iCloud/);
  });
});

describe('the focus', () => {
  it('stays with a field that is only read by now', async () => {
    // A calendar of the phone that turns out to keep the meeting as somebody else's.
    const item = { ...aMonday(), uid: 'one@example.org', organizer: 'boss@example.org' };
    const { title, start, end, all_day, reminders, attendees } = item;
    const file = { uid: item.uid, title, start, end, all_day, reminders, attendees, tzid: BERLIN };
    const on = { opens: 'file', item: { ...file, organizer: item.organizer } } as const;
    const editor = anEditor(aMonday(), { on, form: { becomes: 'new' } });
    await showEditor(editor);
    const place = screen.getByRole('combobox', { name: 'Titel' });
    place.focus();
    editor.form.turn(
      { set: 'becomes', to: 'invitation' },
      { t: (key) => key, language: 'de', begin: () => null, tell: () => {} },
    );
    await settled();
    expect(document.activeElement).toBe(field('Titel'));
    expect(field('Titel')).toHaveAttribute('readonly');
  });
});

describe('closing it without saving', () => {
  const press = (name: string) => fireEvent.click(button(name));
  const asked = () => screen.findByRole('dialog', { name: 'Änderungen verwerfen?' });

  it('goes at once where nothing was typed', async () => {
    const told = await showEditor(aNew());
    press('Abbrechen');
    expect(told.closed).toBe(1);
  });

  it('asks where something was, and stays or goes as you say', async () => {
    const told = await showEditor(aNew());
    fireEvent.change(field('Ort'), { target: { value: 'Raum 3' } });
    press('Abbrechen');
    expect(within(await asked()).getByRole('button', { name: 'Weiter bearbeiten' })).toHaveFocus();
    press('Weiter bearbeiten');
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Verwerfen' })).toBeNull());
    expect([told.closed, field('Ort').value]).toEqual([0, 'Raum 3']);
    fireEvent.keyDown(field('Ort'), { key: 'Escape' });
    await asked();
    press('Verwerfen');
    await waitFor(() => expect(told.closed).toBe(1));
  });

  it('asks for a guest that is typed and not added', async () => {
    const told = await showEditor(aNew());
    const guests = screen.getByRole('combobox', { name: 'Teilnehmer' });
    fireEvent.change(guests, { target: { value: 'kim@example.net' } });
    press('Abbrechen');
    await asked();
    expect(told.closed).toBe(0);
  });

  it('has its invitation sent only once a typed guest is saved with it', async () => {
    const event = aMonday({ attendees: ['ann@example.com'] });
    const editor = anEditor(event, {
      on: stored(event),
      form: { way: 'file' },
      calendars: [aCalendar({ invites_by_file: true })],
    });
    await showEditor(editor);
    const guests = screen.getByRole('combobox', { name: 'Teilnehmer' });
    fireEvent.change(guests, { target: { value: 'kim@example.net' } });
    press('Einladung verschicken …');
    expect(await screen.findByRole('alert')).toHaveTextContent(/^Speichere zuerst\./);
    expect(guests).toHaveValue('kim@example.net');
  });

  it('does not ask for what its calendar takes the event of a file as', async () => {
    const item = { ...aMonday(), uid: 'one@example.org', organizer: 'boss@example.org' };
    const { title, start, end, all_day, reminders, attendees, organizer, uid } = item;
    const file = { uid, title, start, end, all_day, reminders, attendees, organizer, tzid: BERLIN };
    const on = { opens: 'file', item: file } as const;
    const editor = anEditor(aMonday(), { on, form: { becomes: null } });
    const by = { t: (key: string) => key, language: 'de', begin: () => null, tell: () => {} };
    editor.form.turn({ set: 'becomes', to: 'invitation' }, by);
    expect(editor.form.read().form.becomes).toBe('invitation');
    expect(editor.form.changed().is_changed).toBe(false);
  });
});
