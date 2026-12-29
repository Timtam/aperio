import { useState, type InputHTMLAttributes } from 'react';

import { numberTyped } from '@aperio/shared';

type Rest = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  'type' | 'value' | 'min' | 'max' | 'onChange' | 'onBlur'
>;

export interface NumberFieldProps extends Rest {
  /** None where it can be left empty. */
  value: number | null;
  least: number;
  most: number;
  onChange: (next: number) => void;
  /** It is emptied. Without this the number stays, and is there again once you leave. */
  onEmpty?: () => void;
}

/**
 * A field for a whole number. It shows what you type, so that you can empty it on the way to
 * another number; what counts is the last one that was one.
 */
export function NumberField({
  value,
  least,
  most,
  onChange,
  onEmpty,
  ...rest
}: NumberFieldProps) {
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <input
      {...rest}
      type="number"
      min={least}
      max={most}
      value={typed ?? value ?? ''}
      onChange={(e) => {
        const text = e.target.value;
        const number = numberTyped(text, least, most);
        // One that is too big becomes the biggest at once.
        setTyped(number === null || number === Number(text) ? text : null);
        if (number !== null) onChange(number);
        else if (text === '') onEmpty?.();
      }}
      onBlur={() => setTyped(null)}
    />
  );
}
