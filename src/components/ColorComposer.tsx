import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { hexTyped } from '@aperio/shared';

/**
 * Accessible color picker.
 *
 * Browsers' native `<input type="color">` is a black box for screen
 * readers: it announces nothing useful, intercepts no keys, and offers
 * no programmatic way for an assistive technology to choose a value.
 * Per WCAG 2.1.1 ("Keyboard"), every UI must be operable without a
 * mouse — including the color picker.
 *
 * This composite renders both:
 *
 *  - A hex text input (`#rrggbb`) as the *primary* control. It carries
 *    the accessible name, is in the tab order, and accepts any valid
 *    hex code. Invalid input is held locally until the user
 *    types something parseable.
 *  - The native swatch alongside, marked `aria-hidden` and out of the
 *    tab order. Sighted mouse users still get the OS picker; screen
 *    reader users never encounter it.
 *
 * The two inputs are kept in sync: a swatch pick updates the text and
 * commits the value; a text edit updates the swatch and commits on
 * change (only when the text is a valid hex code).
 */
export interface ColorComposerProps {
  value: string;
  onChange: (hex: string) => void;
  /** Accessible name for the text input. */
  label: string;
}

export function ColorComposer({ value, onChange, label }: ColorComposerProps) {
  const { t } = useTranslation();
  const [text, setText] = useState(value);

  // Mirror an external value change into the text field. Important when
  // the parent rebuilds the form from a freshly fetched row, or when
  // another control (e.g. a preset palette later) changes the value.
  useEffect(() => {
    setText(value);
  }, [value]);

  const commit = (typed: string) => {
    const hex = hexTyped(typed);
    setText(hex ?? typed.trim());
    if (hex !== null) onChange(hex);
  };

  const hex = hexTyped(text);

  return (
    <div className="color-composer">
      <input
        type="text"
        className="color-composer__hex"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={(e) => commit(e.target.value)}
        aria-label={label}
        aria-describedby={hex === null ? 'color-composer-help' : undefined}
        spellCheck={false}
        autoComplete="off"
        inputMode="text"
        placeholder="#000000"
      />
      <input
        type="color"
        className="color-composer__swatch"
        value={hex ?? '#000000'}
        onChange={(e) => commit(e.target.value)}
        aria-hidden="true"
        tabIndex={-1}
      />
      {hex === null && (
        <span id="color-composer-help" className="sr-only">
          {t('common.colorComposer.invalidHex')}
        </span>
      )}
    </div>
  );
}
