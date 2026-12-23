import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

/** Quitting while changes still wait is asked about first (F6). */

const h = vi.hoisted(() => ({
  heard: new Map<string, (event: { payload: number }) => void>(),
  invoke: vi.fn((_command: string, _args?: unknown) => Promise.resolve(null)),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, on: (event: { payload: number }) => void) => {
    h.heard.set(name, on);
    return Promise.resolve(() => {});
  },
}));

import { QuitQuestion } from './QuitQuestion';

const commands = () => h.invoke.mock.calls.map(([command]) => command);
const quitting = (payload: number) =>
  act(async () => h.heard.get('quit-question')?.({ payload }));

afterEach(() => {
  h.invoke.mockClear();
  h.heard.clear();
});

describe('the question before quitting', () => {
  it('says how many changes wait, and quits on Yes only', async () => {
    const { unmount } = render(<QuitQuestion />);
    // The backend holds nothing back before the window can ask.
    await waitFor(() =>
      expect(h.invoke.mock.calls).toEqual([['quit_question_ready', { ready: true }]]),
    );
    expect(screen.queryByRole('dialog')).toBeNull();

    await quitting(1);
    const question = screen.getByRole('dialog', { name: 'Aperio trotzdem beenden?' });
    expect(question.textContent).toMatch(/1 Änderung ist noch nicht fertig gesendet\./);
    const no = screen.getByRole('button', { name: 'Abbrechen' });
    await waitFor(() => expect(document.activeElement).toBe(no));
    fireEvent.click(no);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(commands()).toEqual(['quit_question_ready']);

    // Closed once more it asks once more.
    await quitting(2);
    expect(screen.getByRole('dialog').textContent).toMatch(/2 Änderungen sind/);
    fireEvent.click(screen.getByRole('button', { name: 'Beenden' }));
    expect(commands()).toEqual(['quit_question_ready', 'quit_app']);

    // A window that cannot ask any more never keeps Aperio open.
    unmount();
    expect(h.invoke).toHaveBeenLastCalledWith('quit_question_ready', { ready: false });
  });
});
