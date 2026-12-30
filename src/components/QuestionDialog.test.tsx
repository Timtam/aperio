import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { Question } from '@aperio/shared';

import { asks, words } from '@aperio/shared/testing/removals';
import { QuestionDialog } from './QuestionDialog';

function show(choices: Record<string, string>, more: Partial<Question> = {}) {
  const onAnswer = vi.fn();
  const question = { ...asks('reach', 'Wie viel davon?', choices), ...more };
  render(<QuestionDialog question={question} onAnswer={onAnswer} />);
  return onAnswer;
}
/** What its buttons say, without the cross in its corner. */
const labels = () =>
  screen
    .getAllByRole('button')
    .filter((button) => button.closest('.form__actions'))
    .map((button) => button.textContent);

describe('a question of the core', () => {
  it('is read as it opens, with Cancel before its choices', () => {
    show({ keep: 'Behalten', delete: '!Löschen' });
    const dialog = screen.getByRole('dialog', { name: 'Wie viel davon? (Titel)' });
    expect(dialog).toHaveAccessibleDescription('Wie viel davon?');
    expect(labels()).toEqual(['Abbrechen', 'Behalten', 'Löschen']);
    const danger = screen.getByRole('button', { name: 'Löschen' });
    expect(danger).toHaveClass('form__action--danger');
    expect(screen.getByRole('button', { name: 'Behalten' })).not.toHaveClass(
      'form__action--danger',
    );
  });

  it('starts where nothing is taken away', () => {
    show({ delete: '!Löschen', keep: 'Behalten' });
    expect(screen.getByRole('button', { name: 'Behalten' })).toHaveFocus();
  });

  it('starts on Cancel where every choice takes something away', () => {
    show({ one: '!Nur diesen', rest: '!Alle folgenden', all: '!Ganze Serie' });
    expect(screen.getByRole('button', { name: 'Abbrechen' })).toHaveFocus();
  });

  it('starts on the button that changes nothing where the core says so', () => {
    const more = { leave: words('Zeitzone nicht ändern'), leaves_first: true };
    show({ rule: 'Jeden Montag', now: 'Jeden Dienstag' }, more);
    expect(screen.getByRole('button', { name: 'Zeitzone nicht ändern' })).toHaveFocus();
  });

  it('answers with the choice taken, and with none on Cancel and Escape', () => {
    const onAnswer = show({ yes: '!Löschen' });
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(onAnswer.mock.calls).toEqual([['yes'], [null], [null]]);
  });

  it('names the button that takes no choice as the core does', () => {
    const onAnswer = show({ yes: 'Ja, ändern' }, { leave: words('Nein, so lassen') });
    expect(labels()).toEqual(['Nein, so lassen', 'Ja, ändern']);
    fireEvent.click(screen.getByRole('button', { name: 'Nein, so lassen' }));
    expect(onAnswer.mock.calls).toEqual([[null]]);
  });

  it('has a report read sentence by sentence, with a button to close it', () => {
    const text = ['Privat: geändert.', 'Verein: nur lesbar.'].flatMap(words);
    show({}, { text, leave: words('Schließen') });
    expect(labels()).toEqual(['Schließen']);
    // Each a stop of its own: a dialog here is an application for NVDA.
    for (const sentence of ['Privat: geändert.', 'Verein: nur lesbar.']) {
      expect(screen.getByText(sentence)).toHaveAttribute('tabindex', '0');
    }
    expect(screen.getByRole('dialog')).toHaveAccessibleDescription(
      'Privat: geändert. Verein: nur lesbar.',
    );
  });

  it('has a long question read sentence by sentence, a short one at once', () => {
    const text = ['Eins.', 'Zwei.', 'Drei.', 'Vier.'].flatMap(words);
    show({ yes: 'Ja' }, { text });
    expect(screen.getByText('Drei.')).toHaveAttribute('tabindex', '0');
    expect(screen.getByRole('button', { name: 'Ja' })).toHaveFocus();
    show({ yes: 'Ja' }, { text: text.slice(1) });
    expect(screen.getByText('Zwei. Drei. Vier.')).not.toHaveAttribute('tabindex');
  });
});
