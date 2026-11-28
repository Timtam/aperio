import * as MailComposer from 'expo-mail-composer';
import { Platform, Share } from 'react-native';

import type { InvitationMailFile } from '../api/calendar';
import { handInvitationWith, type HandOffDeps, type InvitationHanded } from './invitationHandOff';

export type { InvitationHanded } from './invitationHandOff';

/** The device's mail composer and share sheet. */
const nativeDeps: HandOffDeps = {
  platform: Platform.OS,
  isMailAvailable: MailComposer.isAvailableAsync,
  compose: MailComposer.composeAsync,
  share: async (content) => (await Share.share(content)).action !== Share.dismissedAction,
};

/** Hand the written invitation to the device (`handInvitationWith`). */
export function handInvitation(
  file: InvitationMailFile,
  subject: string,
): Promise<InvitationHanded> {
  return handInvitationWith(file, subject, nativeDeps);
}
