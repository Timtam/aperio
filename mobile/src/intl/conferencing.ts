import type { TFunction } from 'i18next';
import { AccessibilityInfo } from 'react-native';

import { openLink } from './openLink';

/** Opens a detected meeting, and says so where that fails. */
export async function openConference(url: string, t: TFunction): Promise<void> {
  try {
    await openLink(url);
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    AccessibilityInfo.announceForAccessibility(
      t('conferencing.openFailed', { message }),
    );
  }
}
