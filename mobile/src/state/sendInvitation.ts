// The mails of an invitation, on their way from the phone (DESIGN-invitation-file.md, stage
// 5). The host asks, writes the files and says what became of them; here they are handed over
// one after the other.

import { Alert } from 'react-native';

import {
  acting,
  hostCall,
  invitationOf,
  say,
  type Asker,
  type Became,
  type CalendarEvent,
  type InvitationFile,
  type InvitationOffered,
  type InvitationToSend,
  type MailHanded,
} from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';
import { handInvitation } from './handInvitation';
import { whenAlertCanShow } from './whenAlertCanShow';

interface Words {
  t: (key: string, vars?: Record<string, unknown>) => string;
  language: string;
}

/** Hand over the mails of `mail`, with the answers going to `replyTo`. `null` where a
 *  question was left without an answer. */
export function sendInvitation(
  mail: InvitationToSend,
  replyTo: string,
  asker: Asker,
  words: Words,
): Promise<Became | null> {
  return acting(words.t, words.language).asked(async (said) => {
    const dir = CalFfi.cacheDirectory();
    const written = { mail, reply_to: replyTo, dir, said };
    const step = await hostCall('invitation_files', written);
    if (step.step !== 'done') return step;
    const mails: MailHanded[] = [];
    for (const file of step.files) {
      const handed = (await opens(file, words))
        ? await handInvitation(file, step.subject)
        : ({ kind: 'abandoned' } as const);
      mails.push({ mail: file.mail, handed });
    }
    const outcome = await hostCall('invitation_handed', { mails, reply_to: replyTo });
    return { step: 'done', ...outcome };
  }, asker);
}

/** Which of several mails opens now, in an alert, which is read whole before anything else
 *  opens: the share sheet names no recipients, the files share a name, and a sentence that
 *  is only said was cut off by the sheet. */
async function opens({ next }: InvitationFile, { t, language }: Words): Promise<boolean> {
  if (next === null) return true;
  await whenAlertCanShow();
  return new Promise((resolve) => {
    Alert.alert(
      say(next.title, t, language),
      say(next.text, t, language),
      [
        {
          text: t('dialogs.sendInvitation.skipMail'),
          style: 'cancel',
          onPress: () => resolve(false),
        },
        { text: t('dialogs.sendInvitation.openMail'), onPress: () => resolve(true) },
      ],
      { cancelable: true, onDismiss: () => resolve(false) },
    );
  });
}

/** Open the screen with `go` that sends the invitation of `event`, or say why there is none
 *  to send. */
export async function askForInvitation(
  event: CalendarEvent,
  { t, language }: Words,
  go: (params: { offers: InvitationOffered[] }) => void,
): Promise<void> {
  const asked = await invitationOf(event, t, language);
  if ('offers' in asked) {
    go(asked);
    return;
  }
  await whenAlertCanShow();
  const close = { text: t('dialogs.close'), style: 'cancel' as const };
  Alert.alert(t('dialogs.sendInvitation.title'), asked.why, [close]);
}
