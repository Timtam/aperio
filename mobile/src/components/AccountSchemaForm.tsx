import { useTranslation } from 'react-i18next';
import { StyleSheet, Switch, Text, TextInput, View } from 'react-native';

import { say, type AccountForm, type AccountFormField } from '@aperio/shared';

import { RadioGroup } from './RadioGroup';
import { useThemedStyles, type ThemeColors } from '../theme';

const KEYBOARDS = { url: 'url', number: 'number-pad' } as const;

/**
 * The fields of an account, drawn in the order the core has them
 * (`host_core::account_form`), with what is to be known before they are filled in. Which
 * there are, and what they are called, their adapter declares: no provider is known here.
 * Mirrors the desktop's `AccountSchemaForm`.
 *
 * A path (`directory`, `file`) is typed: no picker of this system hands one back to a field.
 */
export function AccountSchemaForm({
  form,
  values,
  onChange,
}: {
  form: AccountForm;
  /** What its fields hold, by their keys (`valuesOf`). */
  values: Record<string, string | boolean>;
  onChange: (key: string, value: string | boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);

  // The name and the hint go with the control; what is seen of them would be read once more
  // on the next swipe.
  const hint = (field: AccountFormField) =>
    field.hint !== null && (
      <Text style={styles.hint} aria-hidden>
        {field.hint}
      </Text>
    );
  const drawn = (field: AccountFormField) => {
    const { key, kind, label, options } = field;
    const value = values[key];
    if (kind === 'bool') {
      return (
        <View key={key} style={styles.switchRow}>
          <View style={styles.switchText}>
            <Text style={styles.label} aria-hidden>
              {label}
            </Text>
            {hint(field)}
          </View>
          <Switch
            value={value === true}
            onValueChange={(on) => onChange(key, on)}
            accessibilityLabel={label}
            accessibilityHint={field.hint ?? undefined}
          />
        </View>
      );
    }
    const text = typeof value === 'string' ? value : '';
    if (kind === 'choice') {
      return (
        <View key={key} style={styles.field}>
          <RadioGroup
            label={label}
            value={text}
            options={options}
            onChange={(chosen) => onChange(key, chosen)}
          />
          {field.hint !== null && <Text style={styles.hint}>{field.hint}</Text>}
        </View>
      );
    }
    return (
      <View key={key} style={styles.field}>
        <Text style={styles.label} aria-hidden>
          {label}
        </Text>
        <TextInput
          style={styles.input}
          value={text}
          onChangeText={(typed) => onChange(key, typed)}
          secureTextEntry={kind === 'secret'}
          keyboardType={kind === 'url' || kind === 'number' ? KEYBOARDS[kind] : 'default'}
          autoCapitalize="none"
          autoCorrect={false}
          accessibilityLabel={label}
          accessibilityHint={field.hint ?? undefined}
        />
        {hint(field)}
      </View>
    );
  };

  return (
    <View style={styles.group}>
      {form.notes.map((note, index) => (
        <Text key={index} style={styles.hint} accessibilityRole="text">
          {say(note, t, i18n.language)}
        </Text>
      ))}
      {form.fields.map(drawn)}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    group: { gap: 12 },
    field: { gap: 4 },
    label: { fontSize: 15, fontWeight: '600', color: c.textPrimary },
    hint: { fontSize: 13, color: c.textSecondary },
    input: {
      borderWidth: 1,
      borderColor: c.border,
      borderRadius: 8,
      paddingHorizontal: 12,
      paddingVertical: 10,
      fontSize: 16,
      color: c.textPrimary,
      backgroundColor: c.surface,
    },
    switchRow: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 12,
    },
    switchText: { flex: 1, gap: 4 },
  });
