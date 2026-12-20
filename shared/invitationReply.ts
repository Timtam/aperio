// The guests' answers to an invitation sent as a file
// (DESIGN-invitation-file.md, stage 6): the sentences both shells say after a
// reply file was read, and the words for the list a meeting shows. Which
// answer counts, and where it is kept, is the core's
// (`host_core::invitation_reply`); this only puts it into words.

import { writeFailureSentence } from './errors';
import type { AttendeeStatus } from './generated/AttendeeStatus';
import type { GuestAnswer } from './generated/GuestAnswer';
import type { ReplyOutcome } from './generated/ReplyOutcome';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What one answer a reply file brought came to, as one sentence. `when`
 *  names an occurrence by its slot (an RFC 3339 instant) in the reader's
 *  words. */
export function replyOutcomeSentence(
  outcome: ReplyOutcome,
  t: Translate,
  when: (iso: string) => string,
): string {
  const title = outcome.title?.trim() || t('fileImport.replies.untitled');
  const values = { guest: outcome.guest, title, address: outcome.address };
  switch (outcome.result.kind) {
    case 'at_provider':
    case 'in_aperio': {
      const status = answeredStatus(outcome.status);
      return outcome.occurrence
        ? t(`fileImport.replies.recordedOccurrence.${status}`, {
            ...values,
            when: when(outcome.occurrence),
          })
        : t(`fileImport.replies.recorded.${status}`, values);
    }
    case 'no_meeting':
      return outcome.title?.trim()
        ? t('fileImport.replies.noMeetingTitled', values)
        : t('fileImport.replies.noMeeting', values);
    case 'not_invited':
      // The address that answered, where the guest's name stands for it: an
      // invited guest answering from another address is told apart (review
      // round 6).
      return outcome.guest.trim().toLowerCase() === outcome.address.trim().toLowerCase()
        ? t('fileImport.replies.notInvited', values)
        : t('fileImport.replies.notInvitedFrom', values);
    case 'provider_invites':
      return t('fileImport.replies.providerInvites', values);
    case 'older':
      // Answers count in the order the guest gave them, not the order the
      // files are opened (`host_core::invitation_reply`).
      return outcome.occurrence
        ? t('fileImport.replies.olderOccurrence', {
            ...values,
            when: when(outcome.occurrence),
          })
        : t('fileImport.replies.older', values);
    case 'failed':
      return ended(t('fileImport.replies.failed', { ...values, message: outcome.result.message }));
    case 'provider_failed':
      // The provider's error in words, and "Try again later." where it is
      // busy (stage 2-3e), never its log text.
      return ended(
        writeFailureSentence('fileImport.replies.failed', outcome.result.error, t, 'message', values),
      );
  }
}

/** `sentence` with a full stop where it ends without one: the sentences of a
 *  file's answers are said one after the other. */
function ended(sentence: string): string {
  return /[.!?…]$/.test(sentence) ? sentence : `${sentence}.`;
}

/** All of a reply file's answers, one sentence each, in the file's order. */
export function replyOutcomesSentence(
  outcomes: readonly ReplyOutcome[],
  t: Translate,
  when: (iso: string) => string,
): string {
  return outcomes.map((outcome) => replyOutcomeSentence(outcome, t, when)).join(' ');
}

/** A reply never says "no answer yet"; read as such it would be tentative's
 *  sentence at most — but the core refuses it before, so this only narrows
 *  the type. */
function answeredStatus(status: AttendeeStatus): 'accepted' | 'declined' | 'tentative' {
  return status === 'accepted' || status === 'declined' ? status : 'tentative';
}

/** One row of a meeting's "Guests' answers": the guest and what they
 *  answered. */
export function guestAnswerText(answer: GuestAnswer, t: Translate): string {
  return t('dialogs.event.guestAnswers.row', {
    guest: answer.name?.trim() || answer.address,
    status: t(`dialogs.event.guestAnswers.status.${answer.status}`),
  });
}
