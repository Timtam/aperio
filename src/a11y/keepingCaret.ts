import { flushSync } from 'react-dom';
import { caretAfter } from '@aperio/shared';

/**
 * Make a `change` of the texts of an open form that the person did not type, and leave
 * the cursor of the field they are typing in at its letter. A field whose text is set
 * anew puts its cursor to the end otherwise.
 */
export function keepingCaret(change: () => void): void {
  const field = document.activeElement;
  if (!(field instanceof HTMLTextAreaElement || isTextInput(field))) {
    change();
    return;
  }
  const { value: before, selectionStart, selectionEnd, selectionDirection } = field;
  flushSync(change);
  if (field.value === before) return;
  const [start, end] = [selectionStart ?? 0, selectionEnd ?? 0].map((caret) =>
    caretAfter(before, field.value, caret),
  );
  field.setSelectionRange(start, end, selectionDirection ?? undefined);
}

function isTextInput(field: Element | null): field is HTMLInputElement {
  return field instanceof HTMLInputElement && field.type === 'text';
}
