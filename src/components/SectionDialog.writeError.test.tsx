import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import { sectionSaved } from '@aperio/shared/testing/taskActions';

/**
 * A section of which only a part was saved stands: the dialog shows what is missing, with
 * Close only — creating it again would make two. One that was not saved can be tried again.
 */

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const STORE = {
  colorLabels: [{ id: 'red', name: 'Rot', color: '#ff0000', position: 0 }],
};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
const announce = vi.fn();
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

const EINKAUF = { id: 's1', list_id: 'L1', name: 'Einkauf', order: 0, color_label: null };

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
  announce.mockClear();
});

async function create(answer: () => Promise<unknown>) {
  invokeMock.mockImplementation((command: string) =>
    command === 'save_section' ? answer() : Promise.resolve([]),
  );
  const onClose = vi.fn();
  const { SectionDialog } = await import('./SectionDialog');
  render(<SectionDialog isOpen onClose={onClose} listId="L1" section={null} />);
  fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Einkauf' } });
  fireEvent.change(screen.getByLabelText('Abschnittsfarbe'), { target: { value: 'red' } });
  fireEvent.click(screen.getByRole('button', { name: 'Anlegen' }));
  return onClose;
}

describe('SectionDialog → what became of the section', () => {
  it('closes and is said where all of it is saved', async () => {
    const onClose = await create(async () => sectionSaved(EINKAUF, 'Abschnitt angelegt.'));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(announce).toHaveBeenCalledWith('Abschnitt angelegt.');
    const section = { list_id: 'L1', before: null, name: 'Einkauf', colour: 'red' };
    expect(invokeMock).toHaveBeenCalledWith('save_section', { section });
  });

  it('turns into a notice where only a part of it is', async () => {
    const half = 'Die Farbe wurde nicht gespeichert.';
    const onClose = await create(async () => sectionSaved(EINKAUF, half, 'partly'));
    expect(await screen.findByText(half)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Anlegen' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('stays open to try again where nothing is', async () => {
    const onClose = await create(async () => {
      throw { code: 'internal', message: 'database is locked' };
    });
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Das hat nicht geklappt: in Aperio ist ein Fehler aufgetreten (database is locked).',
    );
    expect(screen.getByLabelText('Name')).toHaveValue('Einkauf');
    expect(onClose).not.toHaveBeenCalled();
  });
});
