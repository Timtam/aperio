import { forwardRef, useState } from 'react';
import {
  StyleSheet,
  TextInput,
  type TextInputInstance,
  type TextInputProps,
  type TextStyle,
} from 'react-native';

import { numberTyped } from '@aperio/shared';

import { useThemedStyles, type ThemeColors } from '../theme';

export interface NumberFieldProps {
  label: string;
  /** None where it can be left empty. */
  value: number | null;
  least: number;
  most: number;
  onChange: (next: number) => void;
  /** It is emptied. Without this the number stays, and is there again once you leave. */
  onEmpty?: () => void;
  onFocus?: () => void;
  onBlur?: () => void;
  editable?: boolean;
  placeholder?: TextInputProps['placeholder'];
  style?: TextStyle;
}

/**
 * A field for a whole number. It shows what you type, so that you can empty it on the way to
 * another number; what counts is the last one that was one.
 */
export const NumberField = forwardRef<TextInputInstance, NumberFieldProps>(function NumberField(
  {
    label,
    value,
    least,
    most,
    onChange,
    onEmpty,
    onFocus,
    onBlur,
    editable = true,
    placeholder,
    style,
  },
  ref,
) {
  const styles = useThemedStyles(makeStyles);
  const [typed, setTyped] = useState<{ text: string; of: number | null } | null>(null);
  return (
    <TextInput
      ref={ref}
      style={[styles.input, !editable && styles.disabled, style]}
      // Something else can change the number while the field still has the focus.
      value={typed?.of === value ? typed.text : (value?.toString() ?? '')}
      onChangeText={(text) => {
        const number = numberTyped(text, least, most);
        // One that is too big becomes the biggest at once.
        const isWhole = number === null || number === Number(text);
        const emptied = text === '' && onEmpty !== undefined;
        setTyped(isWhole ? { text, of: number ?? (emptied ? null : value) } : null);
        if (number !== null) onChange(number);
        else if (emptied) onEmpty();
      }}
      onFocus={onFocus}
      onBlur={() => {
        setTyped(null);
        onBlur?.();
      }}
      editable={editable}
      keyboardType="number-pad"
      placeholder={placeholder}
      accessibilityLabel={label}
    />
  );
});

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    disabled: { opacity: 0.5 },
  });
