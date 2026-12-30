import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { useRef, useState } from 'react';
import type { TextInputSelectionChangeEvent } from 'react-native';

/**
 * A text that comes into a field while the person types in it leaves the cursor at its
 * letter (`useKeptCaret.ts`), as on the desktop.
 */

const setSelection = vi.fn();

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['requestAnimationFrame', 'cancelAnimationFrame'] });
});
afterEach(() => {
  vi.useRealTimers();
  setSelection.mockClear();
});

/** A field that says "Agenda", with the cursor behind its third letter. */
async function agenda(focused: boolean) {
  const { useKeptCaret } = await import('./useKeptCaret');
  const { result } = renderHook(() => {
    const [text, setText] = useState('Agenda');
    // The form holds what is typed, and has the next text at once.
    const held = useRef(text);
    const { field, onSelectionChange, keep } = useKeptCaret(text);
    const change = (next: (typed: string) => string) =>
      keep(
        () => {
          held.current = next(held.current);
          setText(held.current);
        },
        () => held.current,
      );
    return { text, setText, field, onSelectionChange, change };
  });
  const { field } = result.current;
  const typedIn: unknown = { isFocused: () => focused, setSelection };
  field.current = typedIn as typeof field.current;
  const selection = { start: 3, end: 3 };
  result.current.onSelectionChange({ nativeEvent: { target: 1, selection } } as TextInputSelectionChangeEvent);
  return result;
}
const frame = () => act(() => vi.advanceTimersByTime(20));

it('leaves the cursor at its letter', async () => {
  const shown = await agenda(true);
  act(() => shown.current.change((typed) => `Neu: ${typed}`));
  expect(shown.current.text).toBe('Neu: Agenda');
  // Not before the field has the new text.
  expect(setSelection).not.toHaveBeenCalled();
  frame();
  expect(setSelection.mock.calls).toEqual([[8, 8]]);
});

it('touches nothing where nobody types, or where the text stays', async () => {
  const closed = await agenda(false);
  act(() => closed.current.change((typed) => `${typed}\n\nLink`));
  frame();
  const same = await agenda(true);
  act(() => same.current.change((typed) => typed));
  act(() => same.current.setText('Agendas'));
  frame();
  expect(setSelection).not.toHaveBeenCalled();
});

it('leaves the cursor to somebody who typed on', async () => {
  const shown = await agenda(true);
  act(() => shown.current.change((typed) => `${typed}\n\nLink`));
  act(() => shown.current.setText('Agendas'));
  frame();
  expect(setSelection).not.toHaveBeenCalled();
});
