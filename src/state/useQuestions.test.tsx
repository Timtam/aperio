import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { StrictMode } from 'react';
import { describe, expect, it } from 'vitest';

import type { Asker } from '@aperio/shared';
import { asks } from '../testing/removals';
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

  it('leave those of a later run alone', async () => {
    show();
    const first = begin();
    act(() => first?.done());
    const second = begin();
    let taken: Promise<string | null> | undefined;
    act(() => void (taken = second?.ask(SURE)));
    // The event of the first run has changed, and the core asks once more.
    expect(await first?.ask(asks('guests', 'Absagen?', { tell: '!Absagen' }))).toBeNull();
    act(() => first?.done());
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    expect(await taken).toBe('yes');
    // With nobody asking, it is asked.
    act(() => second?.done());
    act(() => void first?.ask(SURE));
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(begin()).toBeNull();
  });

  it('wait for the run before them where nobody would start it again', async () => {
    show();
    const started: string[] = [];
    let end = () => {};
    const run = (item: string, until: () => Promise<void>) =>
      inTurn(
        item,
        (asker) => {
          started.push(item);
          return until().finally(() => asker.done());
        },
        () => {},
      );
    run('first', () => new Promise((resolve) => (end = resolve)));
    run('second', () => Promise.reject(new Error('lost')));
    run('third', () => Promise.resolve());
    // Dropped once more while it is still on its way: it would start from what it was.
    run('first', () => Promise.resolve());
    run('third', () => Promise.resolve());
    await act(async () => {});
    expect(started).toEqual(['first']);
    await act(async () => end());
    await waitFor(() => expect(started).toEqual(['first', 'second', 'third']));
    await act(async () => run('first', () => Promise.resolve()));
    expect(started).toEqual(['first', 'second', 'third', 'first']);
  });

  it('say so where one waited for its turn until the view was gone', async () => {
    const { unmount } = show();
    let end = () => {};
    const unasked: string[] = [];
    const run = (item: string, until: (asker: Asker) => Promise<unknown>) =>
      inTurn(item, (asker) => until(asker).finally(() => asker.done()), () => unasked.push(item));
    run('first', () => new Promise<void>((resolve) => (end = resolve)));
    run('second', (asker) => asker.ask(SURE));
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
