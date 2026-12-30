import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { StrictMode } from 'react';
import { describe, expect, it } from 'vitest';

import type { Asker } from '@aperio/shared';
import { asks } from '@aperio/shared/testing/removals';
import { useQuestions } from './useQuestions';

/** How a view asks what the core asks. That the focus stays with the questions is in
 *  `AgendaView.delete.test.tsx`. */

let begin: () => Asker | null;
let inTurn: ReturnType<typeof useQuestions>['inTurn'];
function View() {
  const questions = useQuestions();
  ({ begin, inTurn } = questions);
  return <main>{questions.questionDialog}</main>;
}
const SURE = asks('sure', 'Löschen?', { yes: '!Löschen' });
const show = () =>
  render(
    <StrictMode>
      <View />
    </StrictMode>,
  );

describe('the questions of a view', () => {
  it('are one run at a time, also while the first question is on its way', async () => {
    show();
    const asker = begin();
    expect(asker).not.toBeNull();
    expect(begin()).toBeNull();
    let taken: Promise<string | null> | undefined;
    act(() => void (taken = asker?.ask(SURE)));
    expect(begin()).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    expect(await taken).toBe('yes');
    act(() => asker?.done());
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(begin()).not.toBeNull();
  });

  it('are read out again where the same one is asked again', async () => {
    show();
    const asker = begin()!;
    void asker.ask(SURE);
    const first = await screen.findByRole('dialog');
    let again: Promise<string | null>;
    act(() => void (again = asker.ask(asks('sure', 'Das ging nicht. Löschen?', { yes: '!Löschen' }))));
    const dialog = await screen.findByRole('dialog');
    expect(dialog).not.toBe(first);
    expect(dialog).toHaveAccessibleDescription('Das ging nicht. Löschen?');
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    expect(await again!).toBe('yes');
  });

  it('leave those of a later run alone', async () => {
    show();
    const first = begin();
    act(() => first?.done());
    const second = begin();
    let taken: Promise<string | null> | undefined;
    act(() => void (taken = second?.ask(SURE)));
    // The event of the first run has changed, and the core asks once more. It waits.
    let more: Promise<string | null> | undefined;
    act(() => void (more = first?.ask(asks('guests', 'Absagen?', { tell: '!Absagen' }))));
    act(() => first?.done());
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    expect(await taken).toBe('yes');
    expect(screen.queryByRole('button', { name: 'Absagen' })).toBeNull();
    await act(async () => second?.done());
    expect(begin()).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Absagen' }));
    expect(await more).toBe('tell');
  });

  it('are read out where one takes the place of the last of another run', async () => {
    show();
    const first = begin()!;
    act(() => first.done());
    const second = begin()!;
    act(() => void second.ask(SURE));
    const before = await screen.findByRole('dialog');
    await act(async () => {
      void first.ask(asks('sure', 'Absagen?', { yes: '!Absagen' }));
      second.done();
    });
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveAccessibleDescription('Absagen?');
    expect(dialog).not.toBe(before);
    // What is taken away for good starts on the button that leaves it.
    expect(screen.getByRole('button', { name: 'Abbrechen' })).toHaveFocus();
  });

  it('wait for the run before them where nobody would start it again', async () => {
    show();
    const started: string[] = [];
    let end = () => {};
    const run = (item: string, until: () => Promise<void>) =>
      inTurn(
        (asker) => {
          started.push(item);
          return until().finally(() => asker.done());
        },
        () => {},
      );
    void run('first', () => new Promise((resolve) => (end = resolve)));
    const second = run('second', () => Promise.reject(new Error('lost')));
    const third = run('third', () => Promise.resolve());
    await act(async () => {});
    expect(started).toEqual(['first']);
    await act(async () => end());
    await expect(second).rejects.toThrow('lost');
    await third;
    expect(started).toEqual(['first', 'second', 'third']);
  });

  it('say so where one waited for its turn until the view was gone', async () => {
    const { unmount } = show();
    let end = () => {};
    const unasked: string[] = [];
    const run = (item: string, until: (asker: Asker) => Promise<unknown>) =>
      inTurn((asker) => until(asker).finally(() => asker.done()), () => unasked.push(item));
    void run('first', () => new Promise<void>((resolve) => (end = resolve)));
    void run('second', (asker) => asker.ask(SURE));
    await act(async () => {});
    unmount();
    await act(async () => end());
    await waitFor(() => expect(unasked).toEqual(['second']));
  });

  it('are left without an answer where the view goes', async () => {
    const { unmount } = show();
    const asker = begin();
    let taken: Promise<string | null> | undefined;
    act(() => void (taken = asker?.ask(SURE)));
    unmount();
    expect(await taken).toBeNull();
    // The core answered a view that was gone already.
    expect(await asker?.ask(SURE)).toBeNull();
  });
});
