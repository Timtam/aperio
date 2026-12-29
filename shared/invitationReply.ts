// The guests' answers to an invitation sent as a file (DESIGN-invitation-file.md, stage 6):
// the words for the list a meeting shows. Which answer counts, and what became of one in a
// file, is the core's (`host_core::invitation_reply`).

import type { GuestAnswer } from './generated/GuestAnswer';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** One row of a meeting's "Guests' answers": the guest and what they
 *  answered. */
export function guestAnswerText(answer: GuestAnswer, t: Translate): string {
  return t('dialogs.event.guestAnswers.row', {
    guest: answer.name?.trim() || answer.address,
    status: t(`dialogs.event.guestAnswers.status.${answer.status}`),
  });
}
