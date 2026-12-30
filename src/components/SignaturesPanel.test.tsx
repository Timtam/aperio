import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Signature } from '@aperio/shared';

/**
 * The Signatures panel is the shared master/detail selector: ONE listbox
 * (one tab stop) plus a detail pane for the selected signature only. Before,
 * every signature rendered its own name field, text area and delete button —
 * three tab stops each, none of them naming the signature they edited.
 */

vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

import { SignaturesPanel } from './SignaturesPanel';
import { stored } from '@aperio/shared/testing/settingsHost';

afterEach(() => {
  document.body.innerHTML = '';
});

const THREE: Signature[] = [
  { id: 's1', name: 'Raum 12', body: 'Zugang: 4711\nBitte klingeln' },
  { id: 's2', name: 'Abteilung', body: '' },
  { id: 's3', name: 'Hinweis', body: 'Nur Klartext' },
];

/** Presses the button that deletes one, and says yes. */
async function deletes(button: HTMLElement) {
  await act(async () => {
    fireEvent.click(button);
  });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Bestätigen' }));
  });
}

async function open(signatures: Signature[]) {
  stored.signatures = signatures;
  const panel = render(
    <div id="app-root">
      <SignaturesPanel />
    </div>,
  );
  await waitFor(() => expect(screen.queryByText(/geladen|Lade/)).toBeNull());
  // The list shows a moment before one of it is selected.
  if (signatures.length > 0) await screen.findByRole('button', { name: /Signatur löschen/ });
  return panel;
}

describe('SignaturesPanel', () => {
  it('says why it could not be stored each time it is tried', async () => {
    await open(THREE);
    const heard: (string | null)[] = [];
    const line = () => screen.queryByRole('alert')?.textContent ?? null;
    const watched = new MutationObserver(() => heard.push(line()));
    watched.observe(document.body, { childList: true, subtree: true });
    const add = screen.getByRole('button', { name: 'Signatur hinzufügen' });
    for (let tries = 0; tries < 2; tries += 1) {
      stored.refusal = new Error('database is locked');
      await act(async () => void fireEvent.click(add));
      await waitFor(() => expect(line()).toMatch(/database is locked/));
    }
    watched.disconnect();
    // Gone in between, so that a screen reader reads the second one too.
    expect(heard.lastIndexOf(null)).toBeGreaterThan(heard.findIndex((said) => said !== null));
  });

  it('lists every signature in one listbox and edits only the selected one', async () => {
    await open(THREE);

    const listbox = screen.getByRole('listbox', { name: 'Signaturen' });
    const options = within(listbox).getAllByRole('option');
    expect(options).toHaveLength(3);
    // Name plus a summary of the text — the first non-empty line, or a
    // stand-in for an empty body — so the reader knows which is which.
    expect(options[0]).toHaveAccessibleName('Raum 12, Zugang: 4711');
    expect(options[1]).toHaveAccessibleName('Abteilung, noch kein Text');

    // Exactly one detail pane, for the selected signature, and exactly one
    // set of edit controls in the whole panel (the add form's are separate).
    expect(screen.getByRole('heading', { name: 'Signatur Raum 12' })).toBeTruthy();
    const textareas = screen
      .getAllByRole('textbox')
      .filter((el) => el.tagName === 'TEXTAREA');
    expect(textareas).toHaveLength(2);
    expect(screen.getAllByRole('button', { name: /Signatur löschen/ })).toHaveLength(1);

    // Arrowing moves the selection and swaps the detail.
    fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    expect(screen.getByRole('heading', { name: 'Signatur Abteilung' })).toBeTruthy();
    expect(listbox).toHaveAttribute('aria-activedescendant', options[1].id);
  });

  it('writes an edited name on blur for the selected signature only', async () => {
    await open([
      { id: 's1', name: 'Raum 12', body: 'x' },
      { id: 's2', name: 'Abteilung', body: 'y' },
    ]);
    const detail = screen.getByRole('region', { name: 'Signatur Raum 12' });
    const nameField = within(detail).getByRole('textbox', { name: 'Name' });
    fireEvent.change(nameField, { target: { value: 'Raum 13' } });
    await act(async () => {
      fireEvent.blur(nameField);
    });
    expect(stored.signatures).toEqual([
      { id: 's1', name: 'Raum 13', body: 'x' },
      { id: 's2', name: 'Abteilung', body: 'y' },
    ]);
  });

  it('says an edit that could not be saved', async () => {
    await open(THREE);
    stored.refusal = { code: 'internal', message: 'locked' };
    const detail = screen.getByRole('region', { name: 'Signatur Raum 12' });
    const nameField = within(detail).getByRole('textbox', { name: 'Name' });
    fireEvent.change(nameField, { target: { value: 'Raum 13' } });
    await act(async () => {
      fireEvent.blur(nameField);
    });
    expect(screen.getByRole('alert').textContent).toBeTruthy();
    expect(stored.signatures).toEqual(THREE);
    // What was typed is still there, to be stored with the next try.
    expect(nameField).toHaveValue('Raum 13');
    await act(async () => {
      fireEvent.blur(nameField);
    });
    expect(stored.signatures[0].name).toBe('Raum 13');
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('keeps it also where the field is left again before the first try is through', async () => {
    await open(THREE);
    stored.refusal = { code: 'internal', message: 'locked' };
    const detail = screen.getByRole('region', { name: 'Signatur Raum 12' });
    const nameField = within(detail).getByRole('textbox', { name: 'Name' });
    fireEvent.change(nameField, { target: { value: 'Raum 13' } });
    fireEvent.blur(nameField);
    fireEvent.blur(nameField);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBeTruthy());
    expect(nameField).toHaveValue('Raum 13');
  });

  it('after a delete, focus lands on the list and the selection moves to the neighbour', async () => {
    await open(THREE);
    const listbox = screen.getByRole('listbox', { name: 'Signaturen' });
    // Select the middle one, delete it.
    fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    const del = screen.getByRole('button', { name: 'Signatur löschen: Abteilung' });
    del.focus();
    await deletes(del);
    // The delete button unmounted with its pane; focus must not fall to
    // <body> (that drops a screen reader out of application mode).
    await waitFor(() => expect(document.activeElement).toBe(listbox));
    // The selection moved to the deleted one's NEXT neighbour, not the top.
    expect(screen.getByRole('heading', { name: 'Signatur Hinweis' })).toBeTruthy();
    expect(within(listbox).getAllByRole('option')).toHaveLength(2);
  });

  it('a delete that failed leaves the focus on its button and says why', async () => {
    await open(THREE);
    stored.refusal = { code: 'internal', message: 'locked' };
    const del = screen.getByRole('button', { name: 'Signatur löschen: Raum 12' });
    del.focus();
    await deletes(del);
    expect(screen.getByRole('alert').textContent).toBe(
      'Das hat nicht geklappt: in Aperio ist ein Fehler aufgetreten (locked).',
    );
    await waitFor(() => expect(document.activeElement).toBe(del));

    // The next one that goes through takes the sentence away.
    await deletes(del);
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('keeps an edit of a signature another device deleted meanwhile', async () => {
    await open(THREE);
    const detail = screen.getByRole('region', { name: 'Signatur Raum 12' });
    const nameField = within(detail).getByRole('textbox', { name: 'Name' });
    fireEvent.change(nameField, { target: { value: 'Raum 13' } });
    // Gone where it is stored, not yet on screen.
    stored.signatures = THREE.slice(1);
    await act(async () => {
      fireEvent.blur(nameField);
    });
    expect(stored.signatures.map((s) => s.name)).toEqual(['Abteilung', 'Hinweis', 'Raum 13']);
  });

  it('deleting the last signature parks focus on the panel, not on <body>', async () => {
    const { container } = await open([{ id: 's1', name: 'Einzige', body: 'x' }]);
    const del = screen.getByRole('button', { name: 'Signatur löschen: Einzige' });
    del.focus();
    await deletes(del);
    // The list is gone too (empty state) — the panel container is the home.
    expect(screen.queryByRole('listbox')).toBeNull();
    await waitFor(() =>
      expect(document.activeElement).toBe(container.querySelector('.settings-panel')),
    );
  });

  it('says a failed save as the host said it, never "[object Object]"', async () => {
    // Stage 2-3c: a desktop command error is a plain object.
    await open([]);
    stored.refusal = { code: 'internal', message: 'database is locked' };
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), {
      target: { value: 'Neu' },
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Signatur hinzufügen' }));
    });
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Das hat nicht geklappt: in Aperio ist ein Fehler aufgetreten (database is locked).',
    );
  });
});
