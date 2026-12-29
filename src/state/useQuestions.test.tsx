import { act, fireEvent, render, screen } from '@testing-library/react';
import { StrictMode } from 'react';
import { describe, expect, it } from 'vitest';

import type { Asker } from '@aperio/shared';
import { asks } from '../testing/removals';
import { useQuestions } from './useQuestions';

/** How a view asks what the core asks. That the focus stays with the questions is in
 *  `AgendaView.delete.test.tsx`. */

let begin: () => Asker | null;
function View() {
  const questions = useQuestions();
  begin = questions.begin;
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
