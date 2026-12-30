import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { anEvent } from '@aperio/shared/testing/items';
import { words } from '@aperio/shared/testing/removals';

/** The buttons for your answer to an invitation. Whom it goes to and what is said of it is
 *  tested in `host_core::operations::answers_tests`. */

const h = vi.hoisted(() => ({ invoke: vi.fn(), announced: [] as string[] }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => void h.announced.push(text),
}));
import '../api/host';
import { YourAnswer, type YourAnswerProps } from './YourAnswer';

const word = (text: string) => words(text)[0];
const YOURS: YourAnswerProps['yours'] = {
  label: word('Deine Antwort'),
  given: 'needs-action',
  offered: [
    { answer: 'accepted', label: word('Zusagen') },
    { answer: 'tentative', label: word('Vorläufig') },
    { answer: 'declined', label: word('Absagen') },
  ],
};
const SLOT = '2026-12-14T09:00:00Z';
const ON: YourAnswerProps['on'] = {
  opens: 'stored',
  shown: anEvent({ title: 'Planung' }),
  slot: SLOT,
  series: null,
  is_scope_asked: false,
  knows_private: true,
};
const answers = (text: string, stands: string) => ({ said: words(text), stands });
const button = (name: string) => screen.getByRole('button', { name });

afterEach(() => {
  h.invoke.mockReset();
  h.announced.length = 0;
});

function show(more: Partial<YourAnswerProps> = {}) {
  const onAnswered = vi.fn();
  const props = { yours: YOURS, on: ON, scope: 'occurrence' as const, note: null, onAnswered };
  render(<YourAnswer {...props} {...more} />);
  return onAnswered;
}

describe('your answer to an invitation', () => {
  it('goes out for what is meant, is said, and is the one that counts from then on', async () => {
    let finish: (answer: unknown) => void = () => {};
    h.invoke.mockReturnValue(new Promise((resolve) => (finish = resolve)));
    const onAnswered = show();
    expect(screen.getByRole('group', { name: 'Deine Antwort' })).toBeInTheDocument();
    button('Zusagen').focus();
    fireEvent.click(button('Zusagen'));
    // The focus stays, and a second press sends nothing.
    fireEvent.click(button('Absagen'));
    expect(document.activeElement).toBe(button('Zusagen'));
    expect(button('Zusagen')).toHaveAttribute('aria-disabled', 'true');
    await act(async () => finish(answers('Antwort gesendet: Zugesagt.', 'whole')));
    const given = { event: ON.shown, slot: SLOT, scope: 'occurrence', answer: 'accepted' };
    expect(h.invoke.mock.calls).toEqual([['answer_invitation', { given }]]);
    expect(h.announced).toEqual(['Antwort gesendet: Zugesagt.']);
    expect(onAnswered).toHaveBeenCalledTimes(1);
    expect(button('Zusagen')).toHaveAttribute('aria-pressed', 'true');
    expect(button('Absagen')).toHaveAttribute('aria-pressed', 'false');
  });

  it('says why it did not go out, each time, and stays what it was', async () => {
    h.invoke
      .mockResolvedValueOnce(answers('Diesem Termin nicht.', 'nothing'))
      .mockRejectedValueOnce(new Error('kaputt'));
    const onAnswered = show();
    fireEvent.click(button('Absagen'));
    expect((await screen.findByRole('alert')).textContent).toBe('Diesem Termin nicht.');
    fireEvent.click(button('Absagen'));
    await waitFor(() =>
      expect(screen.getByRole('alert').textContent).toMatch(/^Das hat nicht geklappt/),
    );
    expect(button('Absagen')).toHaveAttribute('aria-pressed', 'false');
    expect([onAnswered.mock.calls.length, h.announced]).toEqual([0, []]);
  });

  it('is not offered where nobody could take it', () => {
    show({ note: 'Nicht an alle folgenden.' });
    expect(screen.getByText('Nicht an alle folgenden.').tabIndex).toBe(0);
    expect(screen.queryByRole('button')).toBeNull();
  });
});
