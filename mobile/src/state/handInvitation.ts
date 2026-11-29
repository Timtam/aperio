import * as MailComposer from 'expo-mail-composer';
import * as Sharing from 'expo-sharing';
import { Platform, Share } from 'react-native';

import type { InvitationMailFile } from '../api/calendar';
import { handInvitationWith, type HandOffDeps, type InvitationHanded } from './invitationHandOff';

export type { InvitationHanded } from './invitationHandOff';

/** The device's mail composer and share sheet. iOS shares through React
 *  Native's own sheet, which says whether it was dismissed; Android through
 *  `expo-sharing`, whose provider hands a file from the cache folder on and
 *  says nothing more. */
const nativeDeps: HandOffDeps = {
  isMailAvailable: MailComposer.isAvailableAsync,
  // Android cannot tell what became of the mail, whatever status the module
  // reports: the mail was handed on, no more (review round 3, finding 10).
  compose: async (options) => {
    const result = await MailComposer.composeAsync(options);
    return Platform.OS === 'ios' ? result : { status: 'undetermined' };
  },
  canShare: () => (Platform.OS === 'ios' ? Promise.resolve(true) : Sharing.isAvailableAsync()),
  share: async ({ url, title }) => {
    if (Platform.OS === 'ios') {
      const { action } = await Share.share({ url, title });
      return action === Share.dismissedAction ? 'dismissed' : 'shared';
    }
    await Sharing.shareAsync(url, { mimeType: 'text/calendar', dialogTitle: title });
    return 'unknown';
  },
};

/** Hand the written invitation to the device (`handInvitationWith`). */
export function handInvitation(
  file: InvitationMailFile,
  subject: string,
): Promise<InvitationHanded> {
  return handInvitationWith(file, subject, nativeDeps);
}
