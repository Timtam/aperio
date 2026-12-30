import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  View,
} from 'react-native';

import { linksIn } from '@aperio/shared';

import { openLink } from '../intl/openLink';
import { useThemedStyles, type ThemeColors } from '../theme';

/**
 * Activatable link bar shown under an editable (plain-text) description field —
 * the mobile port of the desktop DescriptionLinks. Detects the URLs / emails in
 * the current text and offers each as a real accessible link button that opens
 * in the OS browser / mail client. The field above stays the editable source of
 * truth; the links update live as the text changes.
 *
 * Renders nothing when the text has no openable links, so callers drop it in
 * unconditionally.
 *
 * ## Where this deliberately differs from the desktop
 *
 * The desktop wraps these in a `role="toolbar"` with a roving tabindex, so Tab
 * reaches the group once instead of once per link. That fixes a keyboard
 * problem which does not exist here: there is no Tab key, and VoiceOver and
 * TalkBack swipe through every element either way. Imposing a toolbar would add
 * a container to swipe past and change nothing.
 *
 * What DOES carry over is the naming. A real invitation labels its links —
 * `Join the meeting: https://…` — and where the description says so, that
 * label is the item's name and the URL is detail. Swiping past "Join the
 * meeting" and "Global call-in numbers" is a different experience from swiping
 * past two ninety-character URLs read out character by character.
 */
export function DescriptionLinks({ text }: { text: string | null | undefined }) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const links = useMemo(() => linksIn(text), [text]);

  if (links.length === 0) {
    return null;
  }

  const open = async (url: string) => {
    try {
      await openLink(url);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      AccessibilityInfo.announceForAccessibility(
        t('descriptionLinks.openFailed', { message }),
      );
    }
  };

  return (
    <View style={styles.group} accessibilityRole="list">
      <Text style={styles.label} accessibilityRole="header">
        {t('descriptionLinks.label')}
      </Text>
      {links.map((link) => (
        <Pressable
          key={link.url}
          accessibilityRole="link"
          accessibilityLabel={
            link.label != null
              ? t('descriptionLinks.openNamed', {
                  label: link.label,
                  url: link.url,
                })
              : t('descriptionLinks.open', { url: link.url })
          }
          onPress={() => void open(link.url)}
          style={({ pressed }) => [styles.item, pressed && styles.pressed]}
        >
          <Text style={styles.itemText} numberOfLines={1}>
            {link.label ?? link.text}
          </Text>
        </Pressable>
      ))}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    group: { gap: 6 },
    label: { fontSize: 14, fontWeight: '600', color: c.textLabel },
    item: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    itemText: { fontSize: 15, fontWeight: '600', color: c.link },
    pressed: { opacity: 0.7 },
  });
