import { AccessibilityInfo, Alert, Linking } from 'react-native';

import {
  ALLOWED_LINK_SCHEMES,
  errorMessage,
  noticeRead,
  noticeWords,
  schemeOf,
  type PrivacyNotice,
} from '@aperio/shared';

import { whenAlertCanShow } from '../state/whenAlertCanShow';

/**
 * What happens to contacts, shown once with the first account that brings some along (DESIGN
 * §10.6); it stays readable in the settings of the contacts. The desktop's
 * `ContactsPrivacyNoticeModal`, as the system's own alert (Toni, 2026-12-01: notices on the
 * phone as native pop-ups). There is no way to cancel, as the account is there by now:
 * whatever closes it counts as read.
 */
export async function showPrivacyNotice(
  notice: PrivacyNotice,
  t: (key: string, values?: Record<string, unknown>) => string,
  language: string,
): Promise<void> {
  const { title, lines, link, close } = noticeWords(notice, t, language);
  const follow = async (url: string) => {
    const scheme = schemeOf(url);
    if (scheme == null || !ALLOWED_LINK_SCHEMES.has(scheme)) return;
    try {
      await Linking.openURL(url);
    } catch (err) {
      const message = t('mobile.error', { message: errorMessage(err) });
      AccessibilityInfo.announceForAccessibility(message);
    }
  };
  await whenAlertCanShow();
  Alert.alert(
    title,
    lines.join('\n\n'),
    [
      ...(link === null
        ? []
        : [
            {
              text: link.label,
              onPress: () => {
                noticeRead();
                void follow(link.url);
              },
            },
          ]),
      // No cancel, but styled as one: VoiceOver's escape gesture presses it.
      { text: close, style: 'cancel' as const, onPress: noticeRead },
    ],
    { cancelable: true, onDismiss: noticeRead },
  );
}
