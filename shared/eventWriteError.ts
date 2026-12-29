// Why a save, a delete or an answer did not happen, in the reader's language.
//
// A core error crosses the hosts as its object (`cal_core::WriteError`,
// stage 2-3d of DESIGN-write-operations.md): the desktop's command error and
// the phone's coded error carry it as JSON in their message, beside the code
// of its kind. Both surfaces read it with the core's own rules
// (`cal_core::shell_error`), which also choose its sentence by its facts
// (`cal_core::failure_words`): a refusal, a leftover, a busy provider, a
// step-wise run's reason. A host's own error (a sync error, an invitation's) is
// words under a code of its own, which the same rules read by its code. Before
// refusals crossed as facts, a blind user heard "forbidden:
// reply-only-invitation: title" read out in English whatever language the app
// ran in.

import { coreRule } from './core';
import type { AfterLandedQuestion } from './generated/AfterLandedQuestion';
import type { Failure } from './generated/Failure';
import type { HandedError } from './generated/HandedError';
import type { Landed } from './generated/Landed';
import type { ShellError } from './generated/ShellError';
import type { WriteError } from './generated/WriteError';
import type { WriteLeftover } from './generated/WriteLeftover';
import type { WriteRefusal } from './generated/WriteRefusal';
import { say } from './say';

/**
 * How long after a write that failed a surface watches what its re-read, and
 * the refresh that read starts, bring (decision 271): the host serves its
 * cache first, and the provider's state comes a moment later. A failure older
 * than this is not what changed the rows.
 */
export const FAILED_WRITE_WATCH_MS = 15_000;

/** An error as the hosts hand it over: a code and a message. */
export interface CodedError {
  code: string;
  message: string;
}

/** The code and message a host error carries as it sent them, or `null`
 *  for any other error: the raw shape {@link handed} starts from, which no
 *  surface reads, since a core error's message is its object. */
function codedError(err: unknown): CodedError | null {
  if (typeof err !== 'object' || err === null) return null;
  const candidate = err as { code?: unknown; message?: unknown };
  return typeof candidate.code === 'string' && typeof candidate.message === 'string'
    ? { code: candidate.code, message: candidate.message }
    : null;
}

/** What Expo puts between its own sentence and the error a native module
 *  threw. A core error's JSON holds no raw new line, so a detail that happens
 *  to say the same words never cuts into it. */
const EXPO_CAUSE = '\n\u2192 Caused by: ';

/**
 * `text` without the sentence Expo puts in front of whatever a native module
 * threw on the phone — "Call to function 'CalFfi.…' has been rejected." on
 * Android, "Calling the '…' function has failed" on iOS — and the new line
 * and `→ Caused by: ` behind it: only what follows is the host's.
 */
function behindExpo(text: string): string {
  const cause = text.lastIndexOf(EXPO_CAUSE);
  return cause === -1 ? text : text.slice(cause + EXPO_CAUSE.length);
}

/**
 * `text` with every lone half of a surrogate pair replaced by U+FFFD, as
 * `String.prototype.toWellFormed` does, which not every engine the surfaces
 * run on has. `JSON.stringify` writes such a half as an escape the core's
 * JSON reader refuses, and an error's words may hold one (a title cut in the
 * middle of an emoji); the readers run in the catch that says a failure, so
 * they never throw on its words.
 */
export function wellFormed(text: string): string {
  let out = '';
  for (let at = 0; at < text.length; at += 1) {
    const unit = text.charCodeAt(at);
    const next = text.charCodeAt(at + 1);
    if (unit >= 0xd800 && unit <= 0xdbff && next >= 0xdc00 && next <= 0xdfff) {
      out += text.slice(at, at + 2);
      at += 1;
    } else {
      out += unit >= 0xd800 && unit <= 0xdfff ? '\ufffd' : text.charAt(at);
    }
  }
  return out;
}

/**
 * `err` as a host handed it: the code it came with, where it came with one,
 * and its message behind Expo's words. An `Error` without a code is its
 * message; any other object its JSON, a core error's object carried as it is
 * among them (a created task's left-out cause, the cause of a save made in
 * part); a bare value its text. Its words well formed ({@link wellFormed}).
 */
function handed(err: unknown): HandedError {
  const given = asHanded(err);
  return {
    code: given.code == null ? null : wellFormed(given.code),
    message: wellFormed(given.message),
  };
}

/** {@link handed}, its words as they came. */
function asHanded(err: unknown): HandedError {
  const known = codedError(err);
  if (known) return { code: known.code, message: behindExpo(known.message) };
  if (err instanceof Error) return { code: null, message: behindExpo(err.message) };
  if (typeof err === 'object' && err !== null) {
    try {
      return { code: null, message: JSON.stringify(err) };
    } catch {
      return { code: null, message: String(err) };
    }
  }
  return { code: null, message: String(err) };
}

/** What the core's rules read from an error as it was handed. */
function readHanded(given: HandedError): ShellError {
  return coreRule('read_shell_error', given);
}

/** What the core's rules read from `err` (`cal_core::shell_error`). */
function read(err: unknown): ShellError {
  return readHanded(handed(err));
}

/**
 * The message of any error as the host sent it, for a log line: what a host
 * error, an `Error` or a bare value carries, behind Expo's words on the
 * phone; any other object, a core error's among them, as its JSON. Never a
 * sentence for the reader: {@link errorMessageText} is that.
 */
export function errorWireText(err: unknown): string {
  return handed(err).message;
}

/**
 * The core error `err` carries, as its object (`cal_core::WriteError`) as the
 * core reads it, or `null` for a host's own error and anything else.
 */
export function writeErrorOf(err: unknown): WriteError | null {
  return read(err).error;
}

/**
 * The code `err` reaches a surface under: a core error's by its kind, a host's
 * own error's as it came; `null` for an error without one.
 */
export function codeOf(err: unknown): string | null {
  return read(err).code;
}

/**
 * Whether a failed write changed anything at the provider, as the core reads
 * it (`cal_core::Error::landed`): `never`, `maybe`, or `partly` for a save
 * that stands in part. A host's own error by the kind its code names, `maybe`
 * where it names none of the core's. Pinned to the `landed` and
 * `host_errors` rows of `writeOutcome.json`.
 */
export function landedOf(err: unknown): Landed {
  return read(err).landed;
}

/**
 * `err` as the core's rules about what to say of it take it. An error without
 * words and without a code goes by its name.
 */
export function failureOf(err: unknown): Failure {
  return {
    ...handed(err),
    name: wellFormed(err instanceof Error ? err.name : String(err)),
  };
}

/**
 * The text of any error for a reader: a core error's detail, its own words
 * without its facts; a host's own error, an `Error` or a bare value as it
 * carries it, behind Expo's words on the phone ({@link errorWireText}).
 */
export function errorMessageText(err: unknown): string {
  const given = handed(err);
  const facts = readHanded(given).error;
  return facts ? (facts.detail ?? '') : given.message;
}

/**
 * The refusal an error says, whatever kind carries it: the kind is the path's
 * (an unknown identity is a network error, the server could not be asked),
 * the refusal is the reason. Its detail is what the provider said behind it.
 */
export function eventWriteRefusal(
  err: unknown,
): { refusal: WriteRefusal; detail: string } | null {
  const facts = writeErrorOf(err);
  const refusal = facts?.refusal;
  if (facts == null || refusal == null) return null;
  return { refusal, detail: (facts.detail ?? '').trim() };
}

/**
 * What a failed write may have left behind, whatever error carried it: a new
 * series that could neither be completed nor removed again (decisions 203,
 * 210), an online meeting whose create answer was lost, or a save that stands
 * in part (277). It always travels as a network
 * error, never as a refusal — a caller that read it as "nothing landed" would
 * undo the rest of a write whose new part stands.
 */
export function eventWriteLeftover(err: unknown): {
  leftover: WriteLeftover;
  /** Whether a series that may stand may stand in its invitees' calendars
   *  (228); no other leftover says so. */
  invited: boolean;
  /** A step-wise run's reason, a machine word; `''` where it names none. */
  why: string;
  /** A save made in part: the step that failed (`cal_core::Error::partly_saved_step`). */
  step: string;
  /** A save made in part: why that step failed, as its own error object
   *  (`Error::after_landed`); a busy provider's too. A meeting that may stand:
   *  why nobody knows (`Error::meeting_may_stand`). */
  cause: WriteError | null;
} | null {
  const facts = writeErrorOf(err);
  const leftover = facts?.leftover;
  if (facts == null || leftover == null) return null;
  const partly = leftover === 'partly-saved';
  const series = leftover === 'created-may-stand';
  return {
    leftover,
    invited: series && facts.invited === true,
    why: facts.why ?? '',
    step: partly ? (facts.step ?? '') : '',
    cause: series ? null : (facts.cause ?? null),
  };
}

/**
 * Whether the provider turned the request away because it is busy (decision
 * 270), whichever error carries the refusal: nothing was written, and trying
 * again later may work.
 */
export function isProviderBusy(err: unknown): boolean {
  return eventWriteRefusal(err)?.refusal === 'provider-busy';
}

/**
 * Whether a failed write certainly changed nothing at the provider
 * ({@link landedOf}): a refusal, a refusing kind, or a request never sent.
 * Anything else may have reached the provider before its answer was lost:
 * most of all a connection that broke, but also a protocol error on an answer
 * that could not be read, or an error without a code. Those are never taken as "nothing happened": a caller
 * that undoes on the strength of it would undo half of a write that went
 * through.
 */
export function writeNeverLanded(err: unknown): boolean {
  return landedOf(err) === 'never';
}

/**
 * What a failed request of a save becomes when an earlier request of the same
 * save had landed (decision 277), as the core says
 * (`cal_core::shell_error::after_landed`): never an error a surface reads as
 * "nothing was changed", and never one that keeps an editor open whose save
 * would write it twice. Whatever the cause, the change stands in part, with
 * the step that did not land and the error it met as its cause: a busy
 * provider, which the sentences say as "try the rest later", or any other,
 * which they say in words (Toni 2026-12-16). The surfaces name the part of the
 * steps `cal_core::failure_words` has a word for. What already says something stands (a
 * leftover) stays as it is, under `network`. For a save a surface sends as several calls;
 * pinned to the `after_landed` and `host_errors` rows of `writeOutcome.json`.
 */
export function afterLanded(err: unknown, step: string): CodedError {
  const question: AfterLandedQuestion = { ...handed(err), step };
  const after = coreRule('after_landed', question);
  // The core hands every error it writes on under a code: `network` here.
  return { code: after.code ?? 'network', message: after.message };
}

/**
 * A write that follows one of the same save that landed: its failure reads as
 * {@link afterLanded} says, never as "nothing was changed".
 */
export async function writeAfterLanded<T>(step: string, write: () => Promise<T>): Promise<T> {
  try {
    return await write();
  } catch (err) {
    throw afterLanded(err, step);
  }
}

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * What to tell the user about a failed write of an event: its sentence by the
 * facts it carries, else why it failed in words, so nothing is ever swallowed.
 */
export function eventWriteErrorMessage(err: unknown, t: Translate): string {
  return say(coreRule('event_write_failed', failureOf(err)), t);
}

/**
 * Why a write failed, as a clause for a sentence of the caller's: the reason
 * {@link eventWriteErrorMessage} gives, without its "Nothing was changed". A
 * split whose new series could not be taken back again did change something,
 * and the sentence that says so must not say the opposite in the middle.
 */
export function eventWriteFailureReason(err: unknown, t: Translate): string {
  return say(coreRule('write_failure_reason', failureOf(err)), t);
}
