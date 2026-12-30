import { useCallback, useEffect, useRef } from 'react';
import type { RefObject } from 'react';
import type { TextInputInstance, TextInputSelectionChangeEvent } from 'react-native';
import { caretAfter } from '@aperio/shared';

/**
 * Leaves the cursor of a field at its letter where its `text` changes without having been
 * typed: a field whose text is set anew puts its cursor behind what came. `keep` makes such a
 * change, `read` says what the field is to hold by then. The desktop's `keepingCaret`.
 */
export function useKeptCaret(text: string): {
  field: RefObject<TextInputInstance | null>;
  onSelectionChange: (event: TextInputSelectionChangeEvent) => void;
  keep: (change: () => void, read: () => string) => void;
} {
  const field = useRef<TextInputInstance>(null);
  const caret = useRef({ start: 0, end: 0 });
  const due = useRef<{ text: string; start: number; end: number } | null>(null);

  const onSelectionChange = useCallback((event: TextInputSelectionChangeEvent) => {
    caret.current = event.nativeEvent.selection;
  }, []);

  const keep = useCallback((change: () => void, read: () => string) => {
    const { start, end } = caret.current;
    const typed = read();
    change();
    const after = read();
    if (after === typed) return;
    due.current = {
      text: after,
      start: caretAfter(typed, after, start),
      end: caretAfter(typed, after, end),
    };
  }, []);

  useEffect(() => {
    const at = due.current;
    due.current = null;
    // Typed on since: the cursor is the person's again.
    if (at?.text !== text || !field.current?.isFocused()) return;
    // A frame later: the native field has the new text by then.
    const frame = requestAnimationFrame(() => field.current?.setSelection(at.start, at.end));
    return () => cancelAnimationFrame(frame);
  }, [text]);

  return { field, onSelectionChange, keep };
}
