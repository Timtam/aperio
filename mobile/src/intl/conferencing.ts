import type { TFunction } from 'i18next';
import { AccessibilityInfo, Linking } from 'react-native';

import { ALLOWED_LINK_SCHEMES, schemeOf } from '@aperio/shared';

/**
 * Opening a detected meeting, in one place.
 *
 * The scheme is re-validated here rather than trusted from the detector: a
 * description is external, attacker-influenceable text, and `Linking.openURL`
 * will happily hand a `javascript:` or an app-scheme URL to whatever claims it.
 * The detector filters too; this is the check that sits next to the actual
 * open, which is the one that has to hold.
 */
export async function openConference(url: string, t: TFunction): Promise<void> {
  const scheme = schemeOf(url);
  if (scheme == null || !ALLOWED_LINK_SCHEMES.has(scheme)) return;
  try {
    await Linking.openURL(url);
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    AccessibilityInfo.announceForAccessibility(
      t('conferencing.openFailed', { message }),
    );
  }
}
