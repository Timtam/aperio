import { useCallback, useEffect, useRef } from 'react';
import type { Dispatch, RefObject, SetStateAction } from 'react';
import type { TextInputInstance, TextInputSelectionChangeEvent } from 'react-native';
import { caretAfter } from '@aperio/shared';

/**
 * Changes the text of a field that the person did not type, and leaves the cursor at its
 * letter while they type in it: a field whose text is set anew puts its cursor behind
 * what came. The desktop's `keepingCaret`.
 */
export function useKeptCaret(
  text: string,
  setText: Dispatch<SetStateAction<string>>,
): {
  field: RefObject<TextInputInstance | null>;
  onSelectionChange: (event: TextInputSelectionChangeEvent) => void;
  change: (next: (typed: string) => string) => void;
} {
  const field = useRef<TextInputInstance>(null);
  const caret = useRef({ start: 0, end: 0 });
  const due = useRef<{ text: string; start: number; end: number } | null>(null);

  const onSelectionChange = useCallback((event: TextInputSelectionChangeEvent) => {
    caret.current = event.nativeEvent.selection;
  }, []);

  const change = useCallback(
    (next: (typed: string) => string) => {
      const { start, end } = caret.current;
      setText((typed) => {
        const after = next(typed);
        due.current =
          after === typed
            ? null
            : {
                text: after,
                start: caretAfter(typed, after, start),
                end: caretAfter(typed, after, end),
              };
        return after;
      });
    },
    [setText],
  );

  useEffect(() => {
    const at = due.current;
    due.current = null;
    // Typed on since: the cursor is the person's again.
    if (at?.text !== text || !field.current?.isFocused()) return;
    // A frame later: the native field has the new text by then.
    const frame = requestAnimationFrame(() => field.current?.setSelection(at.start, at.end));
    return () => cancelAnimationFrame(frame);
  }, [text]);

  return { field, onSelectionChange, change };
}
