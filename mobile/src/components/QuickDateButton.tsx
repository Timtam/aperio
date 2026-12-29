import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { dayOffers, parseDayKey } from '@aperio/shared';

import { formatFullDay } from '../intl/dateFormat';
import { useThemedStyles, type ThemeColors } from '../theme';
import { AppDialog } from './AppDialog';
import { useSettings } from '../state/useSettings';

// The four dates people actually pick, one tap away. Twin of the desktop
// QuickDateButton: the core says which days (`day_offers`).
//
// A fixed, tiny set with nothing to configure: four learnable buttons beat a
// list nobody would maintain, and the full date picker is right beside them.
// Each button names the DATE it will set as well as the offer, so nobody has
// to accept one to find out what it was.

export function QuickDateButton({
  onPick,
}: {
  /** Receives a local `YYYY-MM-DD`. */
  onPick: (dayKey: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const [open, setOpen] = useState(false);

  const { weekStartsOn } = useSettings();
  // Computed on OPEN: a sheet left open across midnight would otherwise still
  // be offering yesterday's idea of "today".
  const offers = open ? dayOffers(weekStartsOn) : [];

  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.quickDate.open')}
        onPress={() => setOpen(true)}
        style={({ pressed }) => [styles.button, pressed && styles.pressed]}
      >
        <Text style={styles.buttonText}>{t('dialogs.quickDate.open')}</Text>
      </Pressable>
      {open && (
        <AppDialog
          visible
          title={t('dialogs.quickDate.title')}
          cancelLabel={t('dialogs.cancel')}
          onCancel={() => setOpen(false)}
        >
          <View style={styles.choices}>
            {offers.map(({ name, day }) => {
              const label = t(`dialogs.quickDate.${name}`, {
                date: formatFullDay(parseDayKey(day)!, i18n.language),
              });
              return (
                <Pressable
                  key={name}
                  accessibilityRole="button"
                  accessibilityLabel={label}
                  onPress={() => {
                    onPick(day);
                    setOpen(false);
                  }}
                  style={({ pressed }) => [styles.choice, pressed && styles.pressed]}
                >
                  <Text style={styles.choiceText}>{label}</Text>
                </Pressable>
              );
            })}
          </View>
        </AppDialog>
      )}
    </>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    button: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    buttonText: { fontSize: 15, fontWeight: '600', color: c.link },
    pressed: { opacity: 0.7 },
    choices: { gap: 8 },
    choice: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    choiceText: { fontSize: 16, color: c.textPrimary },
  });
