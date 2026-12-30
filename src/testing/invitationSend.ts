// The mails the core offers to send to the guests of a meeting invited by file, for tests of
// the surfaces that show and hand them over. Whom it offers which, and what it says, is tested
// in `host_core::invitation_send`.

import type { InvitationOffered, InvitationToSend, MailPlan } from '@aperio/shared';

import { anEvent } from './items';
import { words } from './removals';

/** `question`, about a mail of `mail`. */
export const offered = (
  question: string,
  mail: Partial<InvitationToSend> = {},
): InvitationOffered => ({
  mail: { event: anEvent(), offer: 'invite', to: [], occurrence: null, gone: [], ...mail },
  title: words('Einladung verschicken'),
  question: words(question),
  how: words('Aperio öffnet eine neue Mail.'),
  send: words('Verschicken'),
  leave: words('Später'),
});

/** A mail to `address`, for the whole event. */
export const mailTo = (address: string): MailPlan => ({
  recipients: [{ name: null, address }],
  occurrences: [],
  cancel: false,
  left_out: [],
});
