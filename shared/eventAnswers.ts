// The answers to an invitation, for both editors. Which there are, whom yours goes to and
// what is said of it is the core's (`host_core::event_answers`).

import { acting, type Became } from './acting';
import type { AnswerToGive } from './generated/AnswerToGive';
import type { EventAnswers } from './generated/EventAnswers';
import type { EventForm } from './generated/EventForm';
import type { EventFormOn } from './generated/EventFormOn';
import type { AttendeeStatus } from './generated/AttendeeStatus';
import type { Outcome } from './generated/Outcome';
import { hostCall } from './hostCall';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type { AnswerOffered } from './generated/AnswerOffered';
export type { EventAnswers } from './generated/EventAnswers';
export type { YourAnswer } from './generated/YourAnswer';

export const NO_ANSWERS: EventAnswers = { guests: null, yours: null };

/** The answers to what an editor was opened on. */
export async function readEventAnswers(on: EventFormOn): Promise<EventAnswers> {
  if (on.opens !== 'stored') return NO_ANSWERS;
  return hostCall('event_answers', { event: on.shown, slot: on.slot });
}

/** Answer the invitation that is open, for as much of its series as is meant. */
export async function answerInvitation(
  { shown, slot }: Extract<EventFormOn, { opens: 'stored' }>,
  scope: EventForm['scope'],
  answer: AttendeeStatus,
  t: Translate,
  language: string,
): Promise<Became<Outcome>> {
  const given: AnswerToGive = { event: shown, slot, scope, answer };
  return acting(t, language).done(hostCall('answer_invitation', { given }));
}
