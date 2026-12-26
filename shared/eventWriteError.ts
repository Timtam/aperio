// Why a save, a delete or an answer did not happen, in the reader's language.
//
// A core error crosses the hosts as its object (`cal_core::WriteError`,
// stage 2-3d of DESIGN-write-operations.md): the desktop's command error and
// the phone's coded error carry it as JSON in their message, beside the code
// of its kind. Both surfaces read it with the core's own rules, through their
// binding (`cal_core::shell_error`, installed with
// {@link installShellErrorRules}), and look its sentence up by its facts — a
// refusal, a leftover, a busy provider, a step-wise run's reason. A host's
// own error (a sync error, an invitation's) is words under a code of its own,
// which the same rules read by its code. Before refusals crossed as facts, a
// blind user heard "forbidden: reply-only-invitation: title" read out in
// English whatever language the app ran in.

import type { AfterLandedQuestion } from './generated/AfterLandedQuestion';
import type { HandedError } from './generated/HandedError';
import type { Landed } from './generated/Landed';
import type { ShellError } from './generated/ShellError';
import type { ReadRefusal } from './generated/ReadRefusal';
import type { WriteError } from './generated/WriteError';
import type { WriteLeftover } from './generated/WriteLeftover';
import type { WriteRefusal } from './generated/WriteRefusal';
import { exceptionsLossSentences, type ExceptionsLoss } from './exceptionsLoss';
import { zoneCityText } from './zoneList';

/** The sentence each refusal reads as. Typed by the generated union, so a new
 *  refusal in the core is a compile error here and not an English sentence in
 *  a German dialog. */
const REFUSAL_KEYS: Record<WriteRefusal, string> = {
  'reply-only-invitation': 'dialogs.event.writeError.replyOnly',
  'server-refused': 'dialogs.event.writeError.serverRefused',
  'identity-unknown': 'dialogs.event.writeError.identityUnknown',
  'occurrence-not-writable': 'dialogs.event.writeError.occurrenceNotWritable',
  'unsafe-to-write': 'dialogs.event.writeError.unsafeToWrite',
  'access-not-granted': 'dialogs.event.writeError.accessNotGranted',
  'day-zone-unreadable': 'dialogs.event.writeError.dayZoneUnreadable',
  'copy-unreadable': 'dialogs.event.writeError.copyUnreadable',
  'exceptions-would-be-lost': 'dialogs.event.writeError.exceptionsWouldBeLost',
  'deletions-not-kept': 'dialogs.event.writeError.deletionsNotKept',
  'provider-busy': 'dialogs.event.writeError.providerBusy',
  'uid-taken': 'dialogs.event.writeError.uidTaken',
  'series-zone-not-storable': 'dialogs.event.writeError.seriesZoneNotStorable',
  'section-full': 'dialogs.event.writeError.sectionFull',
  'series-not-storable': 'dialogs.event.writeError.seriesNotStorable',
  'rule-not-storable': 'dialogs.event.writeError.ruleNotStorable',
  'earlier-change-waits': 'dialogs.event.writeError.earlierChangeWaits',
  'subtasks-below': 'dialogs.event.writeError.subtasksBelow',
  'meeting-rule-not-storable': 'dialogs.event.writeError.meetingRuleNotStorable',
};

/** The same refusals as a reason alone, for a sentence that goes on to say
 *  what DID change. */
const REFUSAL_REASON_KEYS: Record<WriteRefusal, string> = {
  'reply-only-invitation': 'dialogs.event.writeError.reason.replyOnly',
  'server-refused': 'dialogs.event.writeError.reason.serverRefused',
  'identity-unknown': 'dialogs.event.writeError.reason.identityUnknown',
  'occurrence-not-writable': 'dialogs.event.writeError.reason.occurrenceNotWritable',
  'unsafe-to-write': 'dialogs.event.writeError.reason.unsafeToWrite',
  'access-not-granted': 'dialogs.event.writeError.reason.accessNotGranted',
  'day-zone-unreadable': 'dialogs.event.writeError.reason.dayZoneUnreadable',
  'copy-unreadable': 'dialogs.event.writeError.reason.copyUnreadable',
  'exceptions-would-be-lost': 'dialogs.event.writeError.reason.exceptionsWouldBeLost',
  'deletions-not-kept': 'dialogs.event.writeError.reason.deletionsNotKept',
  'provider-busy': 'dialogs.event.writeError.reason.providerBusy',
  'uid-taken': 'dialogs.event.writeError.reason.uidTaken',
  'series-zone-not-storable': 'dialogs.event.writeError.reason.seriesZoneNotStorable',
  'section-full': 'dialogs.event.writeError.reason.sectionFull',
  'series-not-storable': 'dialogs.event.writeError.reason.seriesNotStorable',
  'rule-not-storable': 'dialogs.event.writeError.reason.ruleNotStorable',
  'earlier-change-waits': 'dialogs.event.writeError.reason.earlierChangeWaits',
  'subtasks-below': 'dialogs.event.writeError.reason.subtasksBelow',
  'meeting-rule-not-storable': 'dialogs.event.writeError.reason.meetingRuleNotStorable',
};

/** The sentence each leftover reads as (`cal_core::WriteLeftover`): something
 *  was written and may still stand. Typed by the generated union, as above. */
const LEFTOVER_KEYS: Record<WriteLeftover, string> = {
  'created-may-stand': 'dialogs.event.writeError.createdMayStand',
  'meeting-may-stand': 'dialogs.event.writeError.meetingMayStand',
  'partly-saved': 'dialogs.event.writeError.partlySaved',
};

/** The same leftovers as a reason alone. */
const LEFTOVER_REASON_KEYS: Record<WriteLeftover, string> = {
  'created-may-stand': 'dialogs.event.writeError.reason.createdMayStand',
  'meeting-may-stand': 'dialogs.event.writeError.reason.meetingMayStand',
  'partly-saved': 'dialogs.event.writeError.reason.partlySaved',
};

/** The reason a step-wise write gives when its steps took too long
 *  (`cal_core::step_write::OUT_OF_TIME`). */
const OUT_OF_TIME = 'time';

/** The reason a step-wise write gives when the provider kept asking it to wait
 *  (`cal_core::step_write::PROVIDER_BUSY`, decision 276). */
const PROVIDER_BUSY = 'busy';

/** The reason a step-wise write gives when inviting to the finished series
 *  failed (`cal_core::step_write::INVITATION`). */
const INVITATION = 'invitation';

/**
 * How long after a write that failed a surface watches what its re-read, and
 * the refresh that read starts, bring (decision 271): the host serves its
 * cache first, and the provider's state comes a moment later. A failure older
 * than this is not what changed the rows.
 */
export const FAILED_WRITE_WATCH_MS = 15_000;

/** This surface's door into `cal_core::shell_error`. */
export interface ShellErrorRules {
  /** A `HandedError` as JSON in, the `ShellError` read from it as JSON out. */
  shellErrorReadJson(handedJson: string): string;
  /** An `AfterLandedQuestion` as JSON in, the `HandedError` a host would hand
   *  on as JSON out. */
  shellAfterLandedJson(questionJson: string): string;
}

let installedRules: ShellErrorRules | null = null;

/** Bind this surface's door into the core. */
export function installShellErrorRules(rules: ShellErrorRules): void {
  installedRules = rules;
}

function rules(): ShellErrorRules {
  if (installedRules === null) {
    // Loud, not a local fallback: a copy of the rules here is the copy the
    // core exists to replace (DESIGN-write-operations.md, O1).
    throw new Error(
      'shell error rules used before installShellErrorRules() — the surface must bind ' +
        'its door into cal_core::shell_error at startup',
    );
  }
  return installedRules;
}

/** An error as the hosts hand it over: a code and a message. */
export interface CodedError {
  code: string;
  message: string;
}

/** The code and message a host error carries as it sent them, or `null`
 *  for any other error: the raw shape {@link handed} starts from, which no
 *  surface reads, since the code is missing on iOS and a core error's
 *  message is its object. */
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
function wellFormed(text: string): string {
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
  return JSON.parse(rules().shellErrorReadJson(JSON.stringify(given))) as ShellError;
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
 * The code `err` reaches a surface under: a core error's by its kind, on iOS
 * too, where Expo may drop the code; a host's own error's as it came; `null`
 * for an error without one.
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
 * What an error with no text of its own is called, so no reader says nothing:
 * its code, or an `Error`'s name.
 */
export function withoutText(err: unknown): string {
  const code = codeOf(err);
  if (code != null) return code;
  if (err instanceof Error) return err.name;
  return String(err);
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
): { refusal: WriteRefusal; key: string; detail: string } | null {
  const facts = writeErrorOf(err);
  const refusal = facts?.refusal;
  if (facts == null || refusal == null) return null;
  return { refusal, key: REFUSAL_KEYS[refusal], detail: (facts.detail ?? '').trim() };
}

/** The sentence each read refusal reads as, filled with `permission`: the
 *  refusal's detail. Typed by the generated union, so a new refusal in the
 *  core is a compile error here. */
const READ_REFUSAL_KEYS: Record<ReadRefusal, string> = {
  'token-refused': 'dialogs.task.assignees.tokenRefused',
  'import-too-large': 'fileImport.reason.tooLarge',
};

/**
 * The read refusal an error says (`cal_core::ReadRefusal`), whatever kind
 * carried it, with its detail: the permission a read needs, or the file too
 * large to import and its size, for the log.
 */
export function readRefusal(
  err: unknown,
): { refusal: ReadRefusal; key: string; detail: string } | null {
  const facts = writeErrorOf(err);
  const refusal = facts?.read_refusal;
  if (facts == null || refusal == null) return null;
  return { refusal, key: READ_REFUSAL_KEYS[refusal], detail: (facts.detail ?? '').trim() };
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
  key: string;
  /** Whether a series that may stand may stand in its invitees' calendars
   *  (228); no other leftover says so. */
  invited: boolean;
  /** A step-wise run's reason, a machine word; `''` where it names none. */
  why: string;
  /** A save made in part: the step that failed (`cal_core::Error::partly_saved_step`). */
  step: string;
  /** A save made in part: why that step failed, as its own error object
   *  (`Error::after_landed`); a busy provider's too ({@link reasonCause}). A
   *  meeting that may stand: why nobody knows (`Error::meeting_may_stand`). */
  cause: WriteError | null;
} | null {
  const facts = writeErrorOf(err);
  const leftover = facts?.leftover;
  if (facts == null || leftover == null) return null;
  const partly = leftover === 'partly-saved';
  const series = leftover === 'created-may-stand';
  return {
    leftover,
    key: LEFTOVER_KEYS[leftover],
    invited: series && facts.invited === true,
    why: facts.why ?? '',
    step: partly ? (facts.step ?? '') : '',
    cause: series ? null : (facts.cause ?? null),
  };
}

/**
 * The cause a leftover is said with, in words: any but a busy
 * provider, whose sentences say "try the rest later" themselves — and a save
 * whose cause is missing reads the same way, as the core's log text does.
 */
function reasonCause(leftover: { cause: WriteError | null }): WriteError | null {
  const { cause } = leftover;
  return cause != null && cause.refusal !== 'provider-busy' ? cause : null;
}

/**
 * Whether a task save that failed still completed its status change: it
 * stands in part at a step other than the status request
 * (`cal_core::Error::status_landed`, decision 277) — Vikunja's assignees or
 * move, or Google's move, after the fields went. Pinned to the `status_landed`
 * rows of `writeOutcome.json`.
 */
export function writeStatusLanded(err: unknown): boolean {
  return read(err).status_landed;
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
 * Whether the sentence for `err` says the provider is busy: a busy provider
 * ({@link isProviderBusy}), or a new series taken back because it was busy
 * (a series whose deletions were not kept, for the reason `busy`, decision
 * 276). Such a sentence ends with "try again later" (decisions 272, 278).
 */
export function saysBusy(err: unknown): boolean {
  const facts = writeErrorOf(err);
  return (
    facts?.refusal === 'provider-busy' ||
    (facts?.refusal === 'deletions-not-kept' && facts.why === PROVIDER_BUSY)
  );
}

/**
 * The loss a refused save asks about (decisions 243-253): what it would
 * rewrite and how many occurrences it would lose; `null` for any other error.
 */
export function exceptionsLossOf(err: unknown): ExceptionsLoss | null {
  const facts = writeErrorOf(err);
  return facts?.refusal === 'exceptions-would-be-lost' ? (facts.loss ?? null) : null;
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
 * Whether the request never reached the provider (`cal_core::Error::unreached`):
 * nothing was changed, and the sentences say so. Its code is `network`, as a
 * lost answer's is, which may stand.
 */
export function neverSent(err: unknown): boolean {
  return writeErrorOf(err)?.class === 'unreached';
}

/**
 * What a failed request of a save becomes when an earlier request of the same
 * save had landed (decision 277), as the core says
 * (`cal_core::shell_error::after_landed`): never an error a surface reads as
 * "nothing was changed", and never one that keeps an editor open whose save
 * would write it twice. Whatever the cause, the change stands in part, with
 * the step that did not land and the error it met as its cause: a busy
 * provider, which the sentences say as "try the rest later", or any other,
 * which they say in words (Toni 2026-12-16). A task's status request is
 * `status`, which `writeStatusLanded` reads; the surfaces name the part of the
 * steps `PARTLY_SAVED_PART_KEYS` knows. What already says something stands (a
 * leftover) stays as it is, under `network` — except a save made in part
 * under a step that carries OTHER items' writes ({@link OTHER_ITEMS_STEPS}),
 * which is said under that step, with its cause. For the saves a surface
 * sends as several calls (a move's subtasks after their parent, a cascade);
 * pinned to the `after_landed` and `host_errors` rows of `writeOutcome.json`.
 */
export function afterLanded(err: unknown, step: string): CodedError {
  // A refusal beside a write that may have landed: an earlier part of this
  // save stands, so the change stands in part, and the refusal is its
  // certain reason ("Prüfe, was angekommen ist" covers the other).
  const both = refusedBesideMayStand(err);
  if (both) return afterLanded(both.refused, step);
  const question: AfterLandedQuestion = {
    ...handed(err),
    step,
    others: OTHER_ITEMS_STEPS.has(step),
  };
  const after = JSON.parse(rules().shellAfterLandedJson(JSON.stringify(question))) as HandedError;
  // The core hands every error it writes on under a code: `network` here.
  return { code: after.code ?? 'network', message: after.message };
}

/**
 * The steps a surface sends OTHER items' writes under: the family's statuses
 * (`cascade`), the subtasks after their parent (`subtasks`), and the
 * day-start review's writes over several tasks (`batch`, and `undo` taking
 * them back). A leftover one of those items' own save gave names ITS step —
 * a subtask's people, say — which would read as where the whole action
 * stopped (review rounds 2 and 3 of #309); {@link afterLanded} and
 * {@link failureOfWrites} say it under this step instead, keeping its cause.
 * A `cascade` carries the checked task's own failure too, first: wrapped, it
 * names this step as well, so `writeStatusLanded` is read on an item's own
 * error before it is wrapped, as both check-off paths do. The core says it so
 * where it is told the step carries other items' writes (`others`,
 * `Error::after_others_landed`).
 */
const OTHER_ITEMS_STEPS = new Set(['cascade', 'subtasks', 'batch', 'undo']);

/**
 * The steps whose writes stand side by side, with no item of the action's own
 * in front: the day-start review's (`batch`, and `undo` taking them back). A
 * check-off (`cascade`) writes the checked task first, so only ITS refusal is
 * the action's.
 */
const ROOTLESS_STEPS = new Set(['batch', 'undo']);

/** A write turned down as a whole, for a reason other than a busy provider. */
function isRefusal(err: unknown): boolean {
  return writeNeverLanded(err) && !isProviderBusy(err);
}

/** What {@link failureOfWrites} gives for a refusal beside a write that may
 *  have landed: both, under the action's step. */
export interface RefusedBesideMayStand {
  readonly step: string;
  readonly refused: unknown;
  readonly mayStand: unknown;
}

/**
 * The refusal and the write that may have landed, where `err` is
 * {@link failureOfWrites}' result for both; else `null`. A plain object
 * rather than a class, so it reads the same through any copy of this module.
 */
export function refusedBesideMayStand(err: unknown): RefusedBesideMayStand | null {
  if (err == null || typeof err !== 'object') return null;
  const both = (err as { refusedBesideMayStand?: unknown }).refusedBesideMayStand;
  return both != null && typeof both === 'object' ? (both as RefusedBesideMayStand) : null;
}

/**
 * Both, as one error: its code and message are those of the write that may
 * have landed, as the host sent it, so every reader that knows only those
 * (`writeNeverLanded`, `writeStatusLanded`, `isProviderBusy`) reads
 * "something may stand", never "nothing was changed"; the sentences read both
 * (TODO B14, from review round 2 of #309).
 */
function besideMayStand(step: string, refused: unknown, mayStand: unknown): CodedError {
  const both: RefusedBesideMayStand = { step, refused, mayStand };
  return Object.assign(
    { code: codeOf(mayStand) ?? 'network', message: errorWireText(mayStand) },
    { refusedBesideMayStand: both },
  );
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

/**
 * What one action of several writes says when some of them failed
 * (decision 277): the first failure, read as {@link afterLanded} says where
 * another write landed — the change stands in part. Where none landed but
 * one may have (a lost answer), never "nothing was changed": a busy first
 * failure still reads as partly saved, as 277 decided — its sentence says to
 * try the rest later —; any other reads as the failure that may have landed,
 * itself, never as "partly saved" while nothing surely stands (review round 1
 * of #309: one check-off whose answer was lost) — unless it is another item's
 * save made in part, said under this step as {@link afterLanded} says it
 * (review round 3). A refusal beside it — the checked task's own, first in a
 * check-off, or any in the day-start review's writes ({@link ROOTLESS_STEPS})
 * — is said with it ({@link refusedBesideMayStand}): why it was turned down,
 * and that the other may have landed; never "nothing was changed". Where the
 * checked task's own answer was lost, it is that alone, as round 1 decided.
 * Where every write certainly changed nothing, the first failure as itself.
 * The Rust walks keep an answer that may have landed over a later busy one
 * for the same reason.
 */
export function failureOfWrites(
  step: string,
  failures: readonly unknown[],
  landed: boolean,
): unknown {
  const [first] = failures;
  if (landed) return afterLanded(first, step);
  const mayStand = failures.find((err) => !writeNeverLanded(err));
  if (mayStand == null) return first;
  if (isProviderBusy(first)) return afterLanded(first, step);
  if (eventWriteLeftover(mayStand)) {
    return OTHER_ITEMS_STEPS.has(step) ? afterLanded(mayStand, step) : mayStand;
  }
  const refused = ROOTLESS_STEPS.has(step)
    ? failures.find(isRefusal)
    : isRefusal(first)
      ? first
      : undefined;
  return refused == null ? mayStand : besideMayStand(step, refused, mayStand);
}

/**
 * Whether a write met a busy provider: turned away because it is busy
 * ({@link saysBusy}), or saved in part because it turned a later request of
 * the save away (a save made in part whose cause is a busy provider, or
 * names none, decision 277).
 */
export function metBusyProvider(err: unknown): boolean {
  if (saysBusy(err)) return true;
  const leftover = eventWriteLeftover(err);
  return leftover?.leftover === 'partly-saved' && reasonCause(leftover) == null;
}

/**
 * The lane of a task in {@link writeAll}: its account, where its list is
 * known, else its list. A busy provider holds back the rest of its account
 * (one gate per account, `DESIGN-write-operations.md` §9.4.5a), never another
 * account's tasks.
 */
export function taskLane(
  accountOfList: (listId: string) => string | undefined,
): (task: { list_id: string }) => string {
  return (task) => {
    const account = accountOfList(task.list_id);
    return account == null ? `list:${task.list_id}` : `account:${account}`;
  };
}

/**
 * What a {@link writeAll} write gives back when it left its item alone: it
 * wrote nothing, so the item counts neither as landed nor as failed, and a
 * failure beside it never reads as "partly saved" on its account.
 */
export const LEFT_ALONE: unique symbol = Symbol('left alone');

/**
 * The writes one action makes together (the day-start review's "all to
 * today"): one after the other, never side by side, so that a long batch does
 * not set off the provider's throttling by itself. Every write is attempted,
 * except after a busy provider ({@link metBusyProvider}): it would turn the
 * rest of its lane away as well, and each of them would keep it busy longer,
 * so the rest of that lane is held back and counts as not written. Only what
 * can wait (`canWait`) is written all the same: it is kept on this device, not
 * sent. Other lanes go on. Without `laneOf` every item is in one lane. A write
 * that left its item alone says so ({@link LEFT_ALONE}). What landed comes
 * back, with what its write answered (`saved`, in the same order), and the
 * failure reads as {@link failureOfWrites} says — never "nothing was changed"
 * while another write landed or may have. Where the
 * busy provider held writes back, its failure is said first: the rest was
 * never tried, and "try again later" is what to say about it. `null` when
 * every write landed.
 */
export async function writeAll<T, R = unknown>(
  step: string,
  items: readonly T[],
  write: (item: T) => Promise<R | typeof LEFT_ALONE>,
  {
    laneOf = () => '',
    canWait = () => false,
  }: { laneOf?: (item: T) => string; canWait?: (item: T) => boolean } = {},
): Promise<{ landed: T[]; saved: R[]; failure: unknown }> {
  const landed: T[] = [];
  const saved: R[] = [];
  const failures: unknown[] = [];
  // The busy failure that closed each lane.
  const closed = new Map<string, unknown>();
  let heldBack: { err: unknown } | null = null;
  for (const item of items) {
    const lane = laneOf(item);
    if (closed.has(lane) && !canWait(item)) {
      heldBack ??= { err: closed.get(lane) };
      continue;
    }
    try {
      const answer = await write(item);
      if (answer === LEFT_ALONE) continue;
      landed.push(item);
      saved.push(answer);
    } catch (err) {
      failures.push(err);
      if (metBusyProvider(err) && !closed.has(lane)) closed.set(lane, err);
    }
  }
  if (failures.length === 0) return { landed, saved, failure: null };
  const lead = heldBack?.err;
  const said =
    heldBack == null ? failures : [lead, ...failures.filter((err) => err !== lead)];
  return { landed, saved, failure: failureOfWrites(step, said, landed.length > 0) };
}

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * What to tell the user about a failed event write.
 *
 * In order: a refusal; a plain "forbidden" from a provider that gave no
 * reason; a conflict, which means the copy on the server moved on; anything
 * else reads as its code and its own words (a core error's detail, never its
 * JSON), so nothing is ever swallowed.
 */
export function eventWriteErrorMessage(err: unknown, t: Translate): string {
  // A refusal beside a write that may have landed: both, never "nothing was
  // changed".
  const both = refusedBesideMayStand(err);
  if (both) {
    return t(REFUSED_BESIDE_KEYS[both.step] ?? 'dialogs.event.writeError.refusedBesideMayStand.other', {
      reason: eventWriteFailureReason(both.refused, t),
      lost: eventWriteFailureReason(both.mayStand, t),
    });
  }
  // A save that would drop occurrences of a series, on a path that does not
  // ask: what it would rewrite and lose, and that nothing happened.
  const loss = exceptionsLossOf(err);
  if (loss) {
    return t('dialogs.event.writeError.exceptionsWouldBeLostDetail', exceptionsLossSentences(loss, t));
  }
  const leftover = eventWriteLeftover(err);
  if (leftover) return leftoverSentence(leftover, t);
  const facts = writeErrorOf(err);
  if (facts?.refusal) return refusalSentence(facts, facts.refusal, t);
  const code = codeOf(err);
  if (code === 'forbidden') {
    return t('dialogs.event.writeError.forbidden', { detail: errorMessageText(err) });
  }
  if (code === 'conflict') {
    return t('dialogs.event.writeError.changedOnServer');
  }
  // Without its text: that names an id, or a server's page.
  if (code === 'not_found') return t('dialogs.event.writeError.gone');
  if (neverSent(err)) {
    return t('dialogs.event.writeError.unreached', { detail: errorMessageText(err) });
  }
  // The provider cannot do this at all (an iCal subscription, a Webex
  // account without a personal room): said in words with its explanation,
  // as for "forbidden", without the bare code in front.
  if (code === 'unsupported') {
    return t('dialogs.event.writeError.unsupported', { detail: errorMessageText(err) });
  }
  const text = errorMessageText(err);
  // A host error with no text (a provider's 404 with an empty body) reads as
  // its code, never as nothing.
  if (code != null) return text.trim() === '' ? withoutText(err) : `${code}: ${text}`;
  // A plain Error reads as "Error: …" when stringified; the prefix says
  // nothing to a reader.
  const plain = text.replace(/^Error:\s*/, '');
  return plain.trim() === '' ? withoutText(err) : plain;
}

/**
 * Why a write failed, as a clause for a sentence of the caller's: the reason
 * `eventWriteErrorMessage` gives, without its "Nothing was changed". A split
 * whose new series could not be taken back again did change something, and
 * the sentence that says so must not say the opposite in the middle.
 */
export function eventWriteFailureReason(err: unknown, t: Translate): string {
  const both = refusedBesideMayStand(err);
  if (both) {
    return t('dialogs.event.writeError.reason.refusedBesideMayStand', {
      reason: eventWriteFailureReason(both.refused, t),
      lost: eventWriteFailureReason(both.mayStand, t),
    });
  }
  const leftover = eventWriteLeftover(err);
  const cause = leftover ? reasonCause(leftover) : null;
  if (cause && leftover?.leftover === 'partly-saved') {
    return t('dialogs.event.writeError.reason.partlySavedBecause', {
      reason: eventWriteFailureReason(cause, t),
    });
  }
  if (leftover) return t(LEFTOVER_REASON_KEYS[leftover.leftover]);
  const facts = writeErrorOf(err);
  const refusal = facts?.refusal;
  if (facts && refusal) {
    // A series taken back because its steps took too long, because the
    // provider was busy or because inviting failed says so (decisions 213,
    // 276), as its sentence does.
    if (refusal === 'deletions-not-kept') {
      if (facts.why === OUT_OF_TIME) return t('dialogs.event.writeError.reason.deletionsNotKeptTime');
      if (facts.why === PROVIDER_BUSY) return t('dialogs.event.writeError.reason.deletionsNotKeptBusy');
      if (facts.why === INVITATION) return t('dialogs.event.writeError.reason.invitationFailed');
    }
    return t(REFUSAL_REASON_KEYS[refusal], refusalVars(facts));
  }
  const code = codeOf(err);
  if (code === 'forbidden') {
    return t('dialogs.event.writeError.reason.forbidden', { detail: errorMessageText(err) });
  }
  if (code === 'conflict') {
    return t('dialogs.event.writeError.reason.changedOnServer');
  }
  if (code === 'unsupported') {
    return t('dialogs.event.writeError.reason.unsupported', { detail: errorMessageText(err) });
  }
  // Any other kind in words, with the provider's own text behind it: never
  // "auth: …" in the middle of a sentence (Toni, 2026-12-16).
  const worded = neverSent(err)
    ? 'dialogs.event.writeError.reason.code.unreached'
    : code != null
      ? CODE_REASON_KEYS[code]
      : undefined;
  if (worded) {
    const detail = errorMessageText(err).trim();
    return detail === '' ? t(worded) : `${t(worded)} (${detail})`;
  }
  // A code of the host's own (`invitation_file`, a file the desktop could
  // not save; a sync step's, `invitation_no_reply_address` on the phone) has
  // no words: its text alone, still no code in the middle of a sentence; its
  // code only where it has no text, never nothing.
  if (code != null) {
    const detail = errorMessageText(err);
    return detail.trim() === '' ? withoutText(err) : detail;
  }
  return eventWriteErrorMessage(err, t);
}

/** The sentence for a refusal beside a write that may have landed, by the
 *  action's step: a check-off names the family, the day-start review its
 *  tasks; any other step a part. */
const REFUSED_BESIDE_KEYS: Record<string, string> = {
  cascade: 'dialogs.event.writeError.refusedBesideMayStand.family',
  batch: 'dialogs.event.writeError.refusedBesideMayStand.tasks',
  undo: 'dialogs.event.writeError.refusedBesideMayStand.tasks',
};

/** The kinds of error a reason says in words of their own, beyond the
 *  refusals above (`cal_core::Error::code`). */
const CODE_REASON_KEYS: Record<string, string> = {
  auth: 'dialogs.event.writeError.reason.code.auth',
  not_found: 'dialogs.event.writeError.reason.code.notFound',
  network: 'dialogs.event.writeError.reason.code.network',
  protocol: 'dialogs.event.writeError.reason.code.protocol',
  invalid_input: 'dialogs.event.writeError.reason.code.invalidInput',
  internal: 'dialogs.event.writeError.reason.code.internal',
};

/**
 * Why a save stands only in part, in words, where another cause than a busy
 * provider left it so (Toni, 2026-12-16); `null` for a busy provider, whose
 * sentences say so themselves, and for anything else.
 */
export function partlySavedCauseReason(err: unknown, t: Translate): string | null {
  const leftover = eventWriteLeftover(err);
  const cause = leftover?.leftover === 'partly-saved' ? reasonCause(leftover) : null;
  return cause ? eventWriteFailureReason(cause, t) : null;
}

/**
 * Where a save made in part stopped, by the step that failed
 * (`cal_core::PARTLY_SAVED_PARTS`, and the surfaces' own `subtasks` after a
 * moved parent and `section-color` after a new section): the sentence says
 * it stopped there ("beim Speichern der Personen"), never that only that part
 * is missing — the steps after it were not sent either (Vikunja syncs the
 * people before the section). Any other step reads as "partly saved" alone:
 * Exchange's steps have no word a reader knows, and a task's `status` stands
 * for Todoist's section move too while the status is still due (review round
 * 2 of #309).
 */
const PARTLY_SAVED_PART_KEYS: Record<string, string> = {
  assignees: 'dialogs.event.writeError.part.assignees',
  section: 'dialogs.event.writeError.part.section',
  parent: 'dialogs.event.writeError.part.parent',
  members: 'dialogs.event.writeError.part.members',
  photo: 'dialogs.event.writeError.part.photo',
  subtasks: 'dialogs.event.writeError.part.subtasks',
  'section-color': 'dialogs.event.writeError.part.sectionColor',
};

/**
 * What a family's status writes failed with say behind the sentence of a
 * task whose own save stood in part with its status (review rounds 17-21 of
 * #128): that not every task above or below took the new status, with the
 * first reason — the root's sentence says already that part landed. A write
 * that stood in part with its status took it and is left out; empty when
 * every one took it.
 */
export function familyNotAllSentence(failures: readonly unknown[], t: Translate): string {
  const missed = failures.filter((err) => !writeStatusLanded(err));
  if (missed.length === 0) return '';
  return t('dialogs.task.subtasks.familyNotAll', {
    reason: eventWriteFailureReason(missed[0], t),
  });
}

/**
 * A refusal's sentence. A new series taken back after its deleted occurrences
 * could not all be deleted again, or its invitees not be invited (decision
 * 203), says why in words — a machine reason never reaches the reader — and,
 * where an invitation may have gone out, that its cancellation went too (212).
 */
function refusalSentence(facts: WriteError, refusal: WriteRefusal, t: Translate): string {
  if (refusal !== 'deletions-not-kept') {
    return t(REFUSAL_KEYS[refusal], refusalVars(facts));
  }
  const sentence =
    facts.why === OUT_OF_TIME
      ? t('dialogs.event.writeError.deletionsNotKeptTime')
      : facts.why === PROVIDER_BUSY
        ? t('dialogs.event.writeError.deletionsNotKeptBusy')
        : facts.why === INVITATION
          ? t('dialogs.event.writeError.invitationFailed')
          : t(REFUSAL_KEYS[refusal]);
  return facts.invited === true
    ? `${sentence} ${t('dialogs.event.writeError.invitationsCancelledToo')}`
    : sentence;
}

/**
 * What a refusal's sentence is filled with: its detail, and for a zone a
 * calendar cannot store (decision 98a) the city of the error's `zone`, its
 * canonical name (stage 2-3f): a screen reader reads "Vancouver", not
 * `America/Vancouver`. The detail is then a word for the log.
 */
export function refusalVars(facts: Pick<WriteError, 'refusal' | 'detail' | 'zone'>): {
  detail: string;
  city?: string;
} {
  const detail = (facts.detail ?? '').trim();
  if (facts.refusal !== 'series-zone-not-storable') return { detail };
  return { detail, city: zoneCityText(facts.zone ?? '') };
}

/**
 * A save made in part (decision 277): where it stopped, where the step names
 * a part, and why — a busy provider, to try the rest later, or the cause in
 * words, to check what got through (Toni, 2026-12-16).
 */
function partlySavedSentence(
  leftover: NonNullable<ReturnType<typeof eventWriteLeftover>>,
  t: Translate,
): string {
  const partKey = PARTLY_SAVED_PART_KEYS[leftover.step];
  const part = partKey ? t(partKey) : null;
  const cause = reasonCause(leftover);
  if (cause) {
    const reason = eventWriteFailureReason(cause, t);
    return part
      ? t('dialogs.event.writeError.partlySavedWithoutBecause', { part, reason })
      : t('dialogs.event.writeError.partlySavedBecause', { reason });
  }
  return part
    ? t('dialogs.event.writeError.partlySavedWithout', { part })
    : t(leftover.key);
}

/** The sentence of a meeting whose create answer was lost: what is unknown, why,
 *  and where to look before making another. */
function meetingMayStandSentence(
  leftover: NonNullable<ReturnType<typeof eventWriteLeftover>>,
  t: Translate,
): string {
  const cause = reasonCause(leftover);
  return cause
    ? t('dialogs.event.writeError.meetingMayStandBecause', {
        reason: eventWriteFailureReason(cause, t),
      })
    : t(leftover.key);
}

/** A leftover's sentence, and where the invitees may have heard of the write,
 *  that they may hold an invitation (228). */
function leftoverSentence(
  leftover: NonNullable<ReturnType<typeof eventWriteLeftover>>,
  t: Translate,
): string {
  const sentence =
    leftover.leftover === 'partly-saved'
      ? partlySavedSentence(leftover, t)
      : leftover.leftover === 'meeting-may-stand'
        ? meetingMayStandSentence(leftover, t)
        : t(leftover.key);
  return leftover.invited
    ? `${sentence} ${t('dialogs.event.writeError.invitationsMayHaveGone')}`
    : sentence;
}
