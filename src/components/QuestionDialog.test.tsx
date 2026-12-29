import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { asks } from '../testing/removals';
import { QuestionDialog } from './QuestionDialog';

function show(choices: Record<string, string>) {
  const onAnswer = vi.fn();
  const question = asks('reach', 'Wie viel davon?', choices);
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

  it('answers with the choice taken, and with none on Cancel and Escape', () => {
    const onAnswer = show({ yes: '!Löschen' });
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(onAnswer.mock.calls).toEqual([['yes'], [null], [null]]);
  });
});
