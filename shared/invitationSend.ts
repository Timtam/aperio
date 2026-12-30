// Sending an invitation as a file (`host_core::invitation_send`): the core knows who is to
// hear what, asks and says it, and writes the files. A frontend shows it, and hands them over.

import { coreRule } from './core';
import { writeFailedSaid } from './errors';
import type { InvitationFile } from './generated/InvitationFile';
import type { InvitationFiles } from './generated/InvitationFiles';
import type { InvitationOffered } from './generated/InvitationOffered';
import type { InvitationToSend } from './generated/InvitationToSend';
import type { MailHanded } from './generated/MailHanded';
import type { MailPlan } from './generated/MailPlan';
import { hostCall } from './hostCall';
import { seriesIdOf } from './recurrence';
import { say } from './say';
import type { CalendarEvent } from './types';

export type {
  InvitationFile,
  InvitationFiles,
  InvitationOffered,
  InvitationToSend,
  MailHanded,
  MailPlan,
};

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The mail to send about `event` because you ask for it, or why there is none. */
export async function invitationOf(
  event: CalendarEvent,
  t: Translate,
  language: string,
): Promise<{ offers: InvitationOffered[] } | { why: string }> {
  try {
    const ids = { id: seriesIdOf(event), calendar_id: event.calendar_id };
    const step = await hostCall('invitation_of', ids);
    if (step.step === 'done') return { offers: [step] };
    return { why: step.step === 'refused' ? say(step.why, t, language) : '' };
  } catch (err) {
    return { why: writeFailedSaid(err, t) };
  }
}

/** Whether `text` reads as one mail address. */
export function isMailAddress(text: string): boolean {
  return coreRule('is_mail_address', text);
}

const key = (address: string) => address.trim().toLowerCase();

/** The known addresses offered for what is typed: those containing it, but
 *  not the one already there. */
export function replyAddressOffers(known: readonly string[], typed: string): string[] {
  const text = key(typed);
  return known.filter((a) => key(a) !== text && key(a).includes(text));
}
