import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import '../api/host';
import { LOSES, asksFirst, brought, broughtBy } from '@aperio/shared/testing/bringing';
import { anEvent } from '@aperio/shared/testing/items';
import { useDuplicateEvent } from './useDuplicateEvent';

/** Ctrl+D in the views of the calendar. */

const { invokeMock, announced } = vi.hoisted(() => ({
  invokeMock: vi.fn<[string, unknown?], Promise<unknown>>(),
  announced: [] as string[],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../state/dialogStateContext', () => {
  const state = {
    invalidateData: () => {},
    readWait: () => (read: () => Promise<unknown>) => read(),
    stepWriteWait: () => (_: boolean, write: () => Promise<unknown>) => write(),
  };
  return { useDialogState: () => state };
});
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => announced.push(message),
}));

const EVENT = anEvent({ id: 'e1', calendar_id: 'c1', title: 'Teamrunde' });

function View() {
  const { duplicate, duplicateDialog } = useDuplicateEvent();
  return (
    <>
      <button onClick={() => duplicate(EVENT)}>Strg+D</button>
      {duplicateDialog}
    </>
  );
}
/** The view, and a button that leaves it. */
function App() {
  const [shown, setShown] = useState(true);
  return (
    <div id="app-root">
      <button onClick={() => setShown(false)}>Weg</button>
      {shown && <View />}
    </div>
  );
}
const press = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
const question = () => screen.findByRole('dialog', { name: 'Trotzdem?' });
const written = () => broughtBy(invokeMock.mock.calls);

afterEach(() => {
  document.body.innerHTML = '';
  announced.length = 0;
  invokeMock.mockReset();
});

describe('Ctrl+D', () => {
  it('duplicates once, however often it is pressed until that is done', async () => {
    let arrive: (answer: unknown) => void = () => {};
    invokeMock.mockReturnValue(new Promise((resolve) => (arrive = resolve)));
    render(<App />);
    press('Strg+D');
    press('Strg+D');
    await waitFor(() => expect(invokeMock).toHaveBeenCalled());
    await act(async () => arrive(brought('Dupliziert.')));
    expect(announced).toEqual(['Dupliziert.']);
    expect(written()).toMatchObject([{ event_id: 'e1', calendar_id: 'c1', way: 'duplicate' }]);
  });

  it('writes nothing on No, and asks again the next time', async () => {
    const answer = asksFirst(LOSES, brought('Dupliziert.'));
    invokeMock.mockImplementation(async (_command, payload) => answer(payload));
    render(<App />);
    press('Strg+D');
    fireEvent.click(within(await question()).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(written()).toEqual([]);
    press('Strg+D');
    fireEvent.click(within(await question()).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(announced).toEqual(['Dupliziert.']));
    expect(written()).toHaveLength(1);
  });

  it('says that nothing was duplicated where the view is left before the question', async () => {
    let ask: () => void = () => {};
    invokeMock.mockImplementation(
      (_command, payload) =>
        new Promise((resolve) => {
          ask = () => resolve(asksFirst(LOSES, brought('Dupliziert.'))(payload));
        }),
    );
    render(<App />);
    press('Strg+D');
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(1));
    press('Weg');
    await act(async () => ask());
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(/^„Teamrunde“ wurde nicht dupliziert/);
    expect(written()).toEqual([]);
  });
});
