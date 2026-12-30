import { forwardRef, useState, type InputHTMLAttributes } from 'react';

import { typedDayKey } from '@aperio/shared';

type Rest = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  'type' | 'value' | 'min' | 'max' | 'onChange' | 'onBlur' | 'onKeyDown'
>;

export interface DayFieldProps extends Rest {
  /** `YYYY-MM-DD` */
  value: string | null;
  onChange: (next: string | null) => void;
  /** Emptied, the day stays, and is there again once you leave. */
  staysFilled?: boolean;
}

/**
 * A field for a day. It shows what you type: on the way to 2027 a year is 2, 20 and 202, and
 * none of them counts. What does is the last whole day, or none once it is emptied. Some
 * browsers say it is empty already while a part of it is typed. Left at two digits, a year is
 * one of this century.
 */
export const DayField = forwardRef<HTMLInputElement, DayFieldProps>(function DayField(
  { value, onChange, staysFilled = false, ...rest },
  ref,
) {
  const [typed, setTyped] = useState<string | null>(null);
  const settle = () => {
    const day = typed === null ? null : typedDayKey(typed.replace(/^00(?=[1-9])/, '20'));
    setTyped(null);
    if (day !== null) onChange(day);
  };
  return (
    <input
      {...rest}
      ref={ref}
      type="date"
      max="9999-12-31"
      value={typed ?? value ?? ''}
      onChange={(e) => {
        const text = e.target.value;
        const day = typedDayKey(text);
        const isWhole = day !== null || (text === '' && !staysFilled);
        setTyped(isWhole ? null : text);
        if (isWhole) onChange(day);
      }}
      onBlur={settle}
      onKeyDown={(e) => {
        // It sends the form before the field is left.
        if (e.key === 'Enter') settle();
      }}
    />
  );
});
