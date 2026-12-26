import { useId, type Ref } from 'react';

/** A yes or no that a question asks along with its own. */
export interface Choice {
  label: string;
  /** What a yes brings with it. */
  note?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

/** The checkbox of a {@link Choice} in a dialog. `describedBy` is the question it
 *  belongs to, for the one that has the first focus: a dialog's text is not read
 *  otherwise. */
export function ChoiceField({
  choice: { label, note, checked, onChange },
  describedBy,
  inputRef,
}: {
  choice: Choice;
  describedBy?: string;
  inputRef?: Ref<HTMLInputElement>;
}) {
  const noteId = useId();
  return (
    <>
      <label className="form__field form__field--inline">
        <input
          ref={inputRef}
          type="checkbox"
          checked={checked}
          onChange={(e) => onChange(e.target.checked)}
          aria-describedby={[describedBy, note && noteId].filter(Boolean).join(' ') || undefined}
        />
        <span>{label}</span>
      </label>
      {note && (
        <p id={noteId} className="form__hint">
          {note}
        </p>
      )}
    </>
  );
}
