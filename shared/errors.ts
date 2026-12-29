// What to tell a person when something failed, whatever carried the error. The
// core chooses the sentence (`cal_core::failure_words`).

import { coreRule } from './core';
import { failureOf, saysBusy, wellFormed } from './eventWriteError';
import type { Frame } from './generated/Frame';
import type { Slot } from './generated/Slot';
import { say } from './say';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What else a caller's own sentence names. */
type Values = Record<string, string | number>;

const frame = (key: string, reason: string, values: Values): Frame => {
  const slots: Record<string, Slot> = {};
  for (const [name, value] of Object.entries(values)) {
    slots[name] = typeof value === 'string' ? wellFormed(value) : value;
  }
  return { key, reason, slots };
};

/**
 * The message to put in front of a person when something failed: the error's own
 * words, without its facts and without what Expo puts in front of them on the
 * phone. An error with no words (a provider's 404 with an empty body) reads as
 * its code, one with neither as its name: the string is what the screen reader
 * says, and saying nothing is the one outcome that must never happen.
 */
export function errorMessage(err: unknown): string {
  return say(coreRule('failure_words', failureOf(err)), (key) => key);
}

/**
 * The sentence for a READ that failed — a load, a probe, a search, a check of
 * availability. A busy provider and a device without access say so in words
 * that never claim a change was undone: a read changes nothing, and "Nothing
 * was changed" would only confuse (decision 273). Anything else reads as
 * {@link errorMessage}.
 */
export function readErrorMessage(err: unknown, t: Translate): string {
  return say(coreRule('read_failed', failureOf(err)), t);
}

/**
 * A read failure said in the frame `key`, with its reason in the frame's
 * `slot`. A busy provider adds "Try again later." — never how long (decisions
 * 272, 278).
 */
export function readFailureSentence(
  key: string,
  err: unknown,
  t: Translate,
  slot = 'reason',
  values: Values = {},
): string {
  return say(coreRule('read_failed_in', frame(key, slot, values), failureOf(err)), t);
}

/**
 * {@link errorMessage} for a failed write: a refusal reads as its sentence, and
 * so does a leftover (`cal_core::WriteLeftover`: a new series that may stand,
 * decisions 203, 210), a request never sent, and one turned away because
 * somebody else changed the same thing.
 */
export function writeErrorMessage(err: unknown, t: Translate): string {
  return say(coreRule('write_failed', failureOf(err)), t);
}

/** The same where nothing beside it says that something failed. */
export function writeFailedSaid(err: unknown, t: Translate): string {
  return say(coreRule('write_failed_said', failureOf(err)), t);
}

/**
 * The sentence for a write that failed, in a frame of the caller's ("That
 * could not be undone: {reason}"; decision 273). Where part of it landed, the
 * leftover's own sentence says what stands (277); anything else is its reason
 * in the frame, and a busy provider adds "Try again later." (272).
 */
export function writeFailureSentence(
  key: string,
  err: unknown,
  t: Translate,
  slot = 'reason',
  values: Values = {},
): string {
  return say(coreRule('write_failed_in', frame(key, slot, values), failureOf(err)), t);
}

/**
 * `sentence` with "Try again later." after it where `err` says the provider
 * is busy ({@link saysBusy}; decisions 272, 278): a sentence that names the
 * reason alone does not say it.
 */
export function withLaterForBusy(sentence: string, err: unknown, t: Translate): string {
  if (!saysBusy(err)) return sentence;
  return say([{ words: sentence }, { key: 'common.tryAgainLater', slots: {} }], t);
}

/**
 * The sentence for a meeting that could not be created, removed or taken over
 * (decision 273): {@link writeFailureSentence} in the meeting's frame. Where
 * part of it landed — the meeting exists, the event does not carry it — the
 * leftover's own sentence says what stands.
 */
export function meetingFailureSentence(err: unknown, t: Translate): string {
  return writeFailureSentence('conferencing.meetingFailed', err, t, 'message');
}
