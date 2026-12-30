import { fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { ImportedEvent } from '../api/types';
import { button, field, settled, showEditor } from '../testing/eventDialog';
import { aCalendar, aMonday, anEditor, BERLIN } from '@aperio/shared/testing/eventForm';
import { goes, HELD, imported, looked } from '@aperio/shared/testing/fileImport';
import { words } from '@aperio/shared/testing/removals';
import { notSaved, saved, savedBy } from '@aperio/shared/testing/saving';

/**
 * The editor of an event from a file (DESIGN-file-import.md): it looks into the calendar
 * chosen and takes the event as that one does, its own or somebody else's meeting; it says
 * so; and it tells the list of the file what came of it. What a calendar makes of an event is
 * tested in `cal_core::import_into`.
 */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  /** What the calendar makes of it. */
  looks: null as unknown,
  /** What becomes of a save, where it does not just stand. */
  becomes: null as unknown,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));

beforeEach(() => {
  h.looks = looked([goes()]);
  h.becomes = null;
  h.invoke.mockReset().mockImplementation(async (command: string, payload?: unknown) => {
    if (command === 'look_into_calendar') return h.looks;
    if (command === 'save_event') return h.becomes ?? saved(payload);
    return ['list_accounts', 'guest_offers'].includes(command) ? [] : null;
  });
});
afterEach(() => {
  document.body.innerHTML = '';
});

const EVENT = aMonday({ title: 'Jour fixe' });
const OF_FILE = imported('Jour fixe', {
  start: EVENT.start,
  end: EVENT.end,
  tzid: BERLIN,
  end_tzid: BERLIN,
});
/** Somebody else's, which this calendar keeps as theirs. */
const MEETING = { ...OF_FILE, organizer: 'boss@example.org', attendees: ['gast@example.org'] };
const THEIRS = goes({ into: 'invitation', kept: words('Eine Einladung von boss@example.org.') });

const NOTE = 'Nicht übernommen: die Aufgabe „Geschenke besorgen“.';
async function openFile(item: ImportedEvent = OF_FILE) {
  const came: string[] = [];
  const { attendees } = item;
  const calendars = [aCalendar(), aCalendar({ id: 'cal-2', name: 'Arbeit' })];
  const editor = anEditor(EVENT, { on: { opens: 'file', item }, form: { attendees }, calendars });
  const props = { importNote: NOTE, onImported: (as: string) => void came.push(as) };
  const told = await showEditor(editor, props);
  await settled();
  return { ...told, came, editor };
}
const create = () => fireEvent.click(button('Anlegen'));
const sent = () => savedBy(h.invoke.mock.calls);

describe('an event from a file', () => {
  it('says first what was left out, and is saved with the file it is from', async () => {
    const { came } = await openFile();
    expect(screen.getByRole('dialog')).toHaveAccessibleName('Termin aus Datei');
    expect(document.querySelector('form')!.firstElementChild).toHaveTextContent(NOTE);
    create();
    await waitFor(() => expect(came).toEqual(['whole']));
    expect(sent()).toMatchObject([
      { on: { opens: 'file', item: OF_FILE }, form: { becomes: 'new' }, held: 'no' },
    ]);
  });

  it('tells the list one that may stand, so it is not offered again', async () => {
    h.becomes = notSaved('Er steht möglicherweise doch.', { may_stand: true });
    const { came } = await openFile();
    create();
    await waitFor(() => expect(came).toEqual(['in_part']));
    expect((await screen.findByRole('alert')).textContent).toContain('möglicherweise');
  });

  it('tells the list the same of one that stands in part', async () => {
    h.becomes = { ...notSaved('Ein Teil steht.', { may_stand: true }), stands: 'partly' };
    const { came } = await openFile();
    create();
    await waitFor(() => expect(came).toEqual(['in_part']));
  });

  it('hands over that the calendar has it already', async () => {
    h.looks = looked([HELD]);
    await openFile();
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].held).toBe('yes');
  });

  it('is not saved while its calendar is still asked', async () => {
    h.looks = new Promise(() => {});
    await openFile();
    create();
    const why = await screen.findByRole('alert');
    expect(why.textContent).toMatch(/^Aperio prüft noch, ob dieser Termin schon in „Privat“ steht/);
    expect(sent()).toEqual([]);
  });

  it('is asked about anew in another calendar', async () => {
    const { editor } = await openFile();
    h.looks = looked([goes({ into: 'set-aside' })]);
    const calendar = screen.getByRole('combobox', { name: 'Kalender' });
    fireEvent.change(calendar, { target: { value: 'cal-2' } });
    await waitFor(() => expect(editor.form.read().form.becomes).toBe('set-aside'));
  });
});

describe('an invitation from a file', () => {
  it('is only read where its calendar keeps it as theirs, and says so', async () => {
    h.looks = looked([THEIRS]);
    const { announced } = await openFile(MEETING);
    expect(await screen.findByText('Eine Einladung von boss@example.org.')).toBeInTheDocument();
    expect(announced).toEqual(['Eine Einladung von boss@example.org.']);
    expect(field('Titel')).toHaveAttribute('readonly');
    // It can still go to another calendar.
    expect(screen.getByRole('combobox', { name: 'Kalender' })).toBeInTheDocument();
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].form).toMatchObject({ becomes: 'invitation', title: 'Jour fixe' });
  });

  it('keeps the focus on the title when the fields open', async () => {
    let answer = (_: unknown) => {};
    h.looks = new Promise((resolve) => (answer = resolve));
    await openFile(MEETING);
    const title = field('Titel');
    expect(title).toHaveAttribute('readonly');
    title.focus();
    answer(looked([goes()]));
    const typed = await screen.findByRole('combobox', { name: 'Titel' });
    await waitFor(() => expect(document.activeElement).toBe(typed));
  });
});
