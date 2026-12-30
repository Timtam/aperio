import { fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import type { CalendarEvent } from '../api/types';
import { field, showEditor } from '../testing/eventDialog';
import { aMonday, anEditor, stored, WEEKLY } from '@aperio/shared/testing/eventForm';
import { meetingDone, there, toMake } from '@aperio/shared/testing/meetings';

/**
 * "Meeting erzeugen" writes the link into the stored event while its editor stands open: the
 * fields have it then, with what was typed meanwhile and with the caret where it was. Which
 * texts a save compares with afterwards is tested in `cal_core::event_form`.
 */

const LINK = 'https://example.webex.com/meet/m-1';
const EVENT = aMonday({ description: 'Agenda' });
const TEXTS = { location: LINK, description: `Agenda\n\n${LINK}` };

const h = vi.hoisted(() => ({ invoke: vi.fn(), made: null as unknown }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));

beforeEach(() => {
  h.invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === 'event_meeting') return { shown: toMake(), looks: false };
    if (command === 'change_meeting') return h.made;
    return null;
  });
});
afterEach(() => {
  document.body.innerHTML = '';
});

const made = (event: CalendarEvent, ofSeries = false) =>
  meetingDone('Meeting angelegt.', { event, was: event.id, of_series: ofSeries, shown: there() });

it('puts the link into the fields', async () => {
  h.made = made({ ...EVENT, ...TEXTS });
  const editor = anEditor(EVENT);
  await showEditor(editor);
  fireEvent.click(await screen.findByRole('button', { name: 'Meeting erzeugen' }));
  await waitFor(() => expect(field('Ort').value).toBe(LINK));
  expect(field('Beschreibung').value).toBe(TEXTS.description);
  // It is stored, so nothing is left to save.
  expect(editor.form.changed(false).is_changed).toBe(false);
});

it('keeps what was typed while the meeting was being made', async () => {
  let answer = () => {};
  h.made = new Promise((resolve) => (answer = () => resolve(made({ ...EVENT, ...TEXTS }))));
  await showEditor(anEditor(EVENT));
  fireEvent.click(await screen.findByRole('button', { name: 'Meeting erzeugen' }));
  fireEvent.change(field('Ort'), { target: { value: 'Raum 4' } });
  const text = field('Beschreibung');
  text.focus();
  fireEvent.change(text, { target: { value: 'Agenda\nZweiter Punkt' } });
  text.setSelectionRange(10, 14);
  answer();
  await waitFor(() => expect(text.value).toBe(`Agenda\nZweiter Punkt\n\n${LINK}`));
  // The next letter goes where the person was typing, not behind the link.
  expect([text.selectionStart, text.selectionEnd]).toEqual([10, 14]);
  expect(field('Ort').value).toBe('Raum 4');
});

it('asks for as much of the series as is meant', async () => {
  const slot = '2026-11-30T08:00:00Z';
  const recurrence = { rrule: WEEKLY.rrule, exceptions: [] } as CalendarEvent['recurrence'];
  const series = { ...EVENT, id: 'series', recurrence };
  const on = stored(series, { slot, series, is_scope_asked: true });
  h.made = made({ ...series, ...TEXTS }, true);
  await showEditor(anEditor(series, { on, form: { scope: 'series', repeat: WEEKLY } }));
  fireEvent.click(await screen.findByRole('button', { name: 'Meeting erzeugen' }));
  await waitFor(() => expect(field('Ort').value).toBe(LINK));
  const [, asked] = h.invoke.mock.calls.find(([name]) => name === 'change_meeting')!;
  expect(asked).toMatchObject({ on: { event_id: 'series', slot, scope: 'series' } });
});
