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
  compose: MailComposer.composeAsync,
  canShare: () => (Platform.OS === 'ios' ? Promise.resolve(true) : Sharing.isAvailableAsync()),
  share: async ({ url, title }) => {
    if (Platform.OS === 'ios') {
      return (await Share.share({ url, title })).action !== Share.dismissedAction;
    }
    await Sharing.shareAsync(url, { mimeType: 'text/calendar', dialogTitle: title });
    return true;
  },
};

/** Hand the written invitation to the device (`handInvitationWith`). */
export function handInvitation(
  file: InvitationMailFile,
  subject: string,
): Promise<InvitationHanded> {
  return handInvitationWith(file, subject, nativeDeps);
}
