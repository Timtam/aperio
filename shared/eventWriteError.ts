// Why a save, a delete or an answer did not happen, in the reader's language.
//
// A refusal crosses several layers — the adapter, the host's error type, a
// Tauri command or the phone's native module — and every one of them carries
// only text. So the adapter starts the message with a token from
// `cal_core::WriteRefusal`, and both surfaces look the sentence up here.
// Before this, a blind user heard "forbidden: reply-only-invitation: title"
// read out in English whatever language the app ran in.

import type { WriteLeftover } from './generated/WriteLeftover';
import type { WriteRefusal } from './generated/WriteRefusal';
import {
  exceptionsLossSentences,
  parseExceptionsLoss,
  type ExceptionsLoss,
} from './exceptionsLoss';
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
};

const TOKENS = Object.keys(REFUSAL_KEYS) as WriteRefusal[];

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
};

/** The sentence each leftover reads as (`cal_core::WriteLeftover`): something
 *  was written and may still stand. Typed by the generated union, as above. */
const LEFTOVER_KEYS: Record<WriteLeftover, string> = {
  'created-may-stand': 'dialogs.event.writeError.createdMayStand',
  'partly-saved': 'dialogs.event.writeError.partlySaved',
};

/** The same leftovers as a reason alone. */
const LEFTOVER_REASON_KEYS: Record<WriteLeftover, string> = {
  'created-may-stand': 'dialogs.event.writeError.reason.createdMayStand',
  'partly-saved': 'dialogs.event.writeError.reason.partlySaved',
};

const LEFTOVER_TOKENS = Object.keys(LEFTOVER_KEYS) as WriteLeftover[];

/** The word a step-wise write's detail starts with when the invitees may have
 *  heard of it (`cal_core::step_write::INVITED`). */
const INVITED = 'invited';

/** The reason a step-wise write gives when its steps took too long
 *  (`cal_core::step_write::OUT_OF_TIME`). */
const OUT_OF_TIME = 'time';

/** The reason a step-wise write gives when the provider kept asking it to wait
 *  (`cal_core::step_write::PROVIDER_BUSY`, decision 276). */
const PROVIDER_BUSY = 'busy';

/**
 * How long after a write that failed a surface watches what its re-read, and
 * the refresh that read starts, bring (decision 271): the host serves its
 * cache first, and the provider's state comes a moment later. A failure older
 * than this is not what changed the rows.
 */
export const FAILED_WRITE_WATCH_MS = 15_000;

/**
 * The word the core puts last behind a busy detail for the wait the provider
 * named (`wait=<seconds>`, from the error's `wait_ms`). The wait travels with
 * the refusal, for the account's gate to honour from stage 1b-1b on; a surface
 * only reads past it.
 */
const WAIT_WORD = /^wait=\d+$/;

/**
 * The detail of a write that settles in steps, as the core writes it from the
 * error's facts (`why`, `invited`, `wait_ms`): its reason, a machine word for
 * the log, and whether the invitees may have heard of it — an invitation went
 * out, so a take-back sent its cancellation too (decisions 212, 264), or what
 * may stand may stand in their calendars (228). The wait the provider named
 * behind it is no part of either.
 */
export function stepDetail(detail: string): { invited: boolean; why: string } {
  const words = detail.trim().split(/\s+/).filter(Boolean);
  if (words.length > 0 && WAIT_WORD.test(words[words.length - 1])) words.pop();
  const invited = words[0] === INVITED;
  return { invited, why: (invited ? words.slice(1) : words).join(' ') };
}

/** An error as the hosts hand it over: a code and a message. */
export interface CodedError {
  code: string;
  message: string;
}

/** The code and message a host error carries, or `null` for any other error. */
export function codedError(err: unknown): CodedError | null {
  if (typeof err !== 'object' || err === null) return null;
  const candidate = err as { code?: unknown; message?: unknown };
  return typeof candidate.code === 'string' && typeof candidate.message === 'string'
    ? { code: candidate.code, message: candidate.message }
    : null;
}

/**
 * What an error with no text of its own is called, so no reader says nothing:
 * its code, or an `Error`'s name.
 */
export function withoutText(err: unknown): string {
  const known = codedError(err);
  if (known) return known.code;
  if (err instanceof Error) return err.name;
  return String(err);
}

/** What Expo puts before the error a native module threw. */
const EXPO_CAUSE = '\u2192 Caused by: ';

/**
 * The text of any error, as a host, an `Error` or a bare value carries it.
 *
 * On the phone, Expo wraps whatever a native module threw in a sentence of its
 * own — "Call to function 'CalFfi.…' has been rejected." on Android, "Calling
 * the '…' function has failed" on iOS — followed by `→ Caused by: ` and the
 * module's own message. Only that last part is the host's: a refusal token
 * starts it, and read with the wrapper in front, no refusal was ever found on
 * the phone and a blind user heard Expo's English instead.
 */
export function errorMessageText(err: unknown): string {
  const known = codedError(err);
  const raw = known ? known.message : err instanceof Error ? err.message : String(err);
  const cause = raw.lastIndexOf(EXPO_CAUSE);
  return cause === -1 ? raw : raw.slice(cause + EXPO_CAUSE.length);
}

/**
 * The refusal a message names, whatever error carried it.
 *
 * The token is read from the start of the message and not from the code: a
 * refusal travels as whichever error its layer already used, and an unknown
 * identity, for one, is a network error (the server could not be asked).
 */
export function eventWriteRefusal(
  err: unknown,
): { refusal: WriteRefusal; key: string; detail: string } | null {
  const message = errorMessageText(err).trim();
  for (const refusal of TOKENS) {
    if (!message.startsWith(refusal)) continue;
    const rest = message.slice(refusal.length);
    if (rest === '') return { refusal, key: REFUSAL_KEYS[refusal], detail: '' };
    if (rest.startsWith(':')) {
      return { refusal, key: REFUSAL_KEYS[refusal], detail: rest.slice(1).trim() };
    }
  }
  return null;
}

/**
 * What a failed write may have left behind, whatever error carried it: a new
 * series that could neither be completed nor removed again (decisions 203,
 * 210). It always travels as a network error, never as a refusal — a caller
 * that read it as "nothing landed" would undo the rest of a write whose new
 * part stands.
 */
export function eventWriteLeftover(err: unknown): {
  leftover: WriteLeftover;
  key: string;
  detail: string;
  invited: boolean;
  /** A save made in part: the step that failed (`cal_core::Error::partly_saved_step`). */
  step: string;
  /** A save made in part for another cause than a busy provider: that cause,
   *  as the hosts hand errors over (`Error::after_landed`). */
  cause: { code?: string; message: string } | null;
} | null {
  const message = errorMessageText(err).trim();
  for (const leftover of LEFTOVER_TOKENS) {
    if (!message.startsWith(leftover)) continue;
    const rest = message.slice(leftover.length);
    if (rest !== '' && !rest.startsWith(':')) continue;
    const detail = rest.slice(1).trim();
    const partly = leftover === 'partly-saved' ? partlySavedDetail(detail) : null;
    return {
      leftover,
      key: LEFTOVER_KEYS[leftover],
      detail,
      // Only a series that may stand can stand in the invitees' calendars
      // (228); a save made in part names its step, never "invited".
      invited: leftover === 'created-may-stand' && stepDetail(detail).invited,
      step: partly?.step ?? '',
      cause: partly?.cause ?? null,
    };
  }
  return null;
}

/** The codes the hosts hand errors over under (`cal_core::Error::code`). */
const HOST_CODES = new Set([
  'auth',
  'forbidden',
  'not_found',
  'conflict',
  'network',
  'protocol',
  'invalid_input',
  'unsupported',
  'internal',
]);

/**
 * A partly saved write's detail read apart: the step, its first word, then
 * the cause behind it — `code: text`, or a text alone for an error that came
 * without a known code — or none for a busy provider.
 */
function partlySavedDetail(detail: string): {
  step: string;
  cause: { code?: string; message: string } | null;
} {
  const trimmed = detail.trim();
  const space = trimmed.search(/\s/);
  const step = space === -1 ? trimmed : trimmed.slice(0, space);
  const behind = space === -1 ? '' : trimmed.slice(space).trim();
  if (behind === '') return { step, cause: null };
  const colon = behind.indexOf(':');
  const code = colon === -1 ? '' : behind.slice(0, colon);
  return HOST_CODES.has(code)
    ? { step, cause: { code, message: behind.slice(colon + 1).trim() } }
    : { step, cause: { message: behind } };
}

/** The step a task's status request goes under (`cal_core::STATUS_STEP`). */
const STATUS_STEP = 'status';

/**
 * Whether a task save that failed still completed its status change: it
 * stands in part at a step other than the status request
 * (`cal_core::Error::status_landed`, decision 277) — Vikunja's assignees or
 * move, or Google's move, after the fields went. Pinned to the `status_landed`
 * rows of `writeOutcome.json`.
 */
export function writeStatusLanded(err: unknown): boolean {
  const leftover = eventWriteLeftover(err);
  return leftover?.leftover === 'partly-saved' && leftover.step !== STATUS_STEP;
}

/**
 * Whether the provider turned the request away because it is busy (decision
 * 270), whichever error carries the token: nothing was written, and trying
 * again later may work.
 */
export function isProviderBusy(err: unknown): boolean {
  return eventWriteRefusal(err)?.refusal === 'provider-busy';
}

/**
 * Whether the sentence for `err` says the provider is busy: a busy provider
 * ({@link isProviderBusy}), or a new series taken back because it was busy
 * (`deletions-not-kept: busy`, decision 276). Such a sentence ends with "try
 * again later" (decisions 272, 278).
 */
export function saysBusy(err: unknown): boolean {
  if (isProviderBusy(err)) return true;
  const refusal = eventWriteRefusal(err);
  return (
    refusal?.refusal === 'deletions-not-kept' && stepDetail(refusal.detail).why === PROVIDER_BUSY
  );
}

/**
 * The loss a refused save asks about (decisions 243-253): what it would
 * rewrite and how many occurrences it would lose; `null` for any other error.
 */
export function exceptionsLossOf(err: unknown): ExceptionsLoss | null {
  const refusal = eventWriteRefusal(err);
  return refusal?.refusal === 'exceptions-would-be-lost'
    ? parseExceptionsLoss(refusal.detail)
    : null;
}

/**
 * The codes with which a host says a write was turned down as a whole: the
 * copy on the server moved on, the account may not, the write made no sense,
 * the event is gone, the sign-in failed, the provider cannot do it.
 */
const REFUSED_CODES = new Set([
  'conflict',
  'forbidden',
  'invalid_input',
  'not_found',
  'auth',
  'unsupported',
]);

/**
 * Whether a failed write certainly changed nothing at the provider.
 *
 * A refusal token or a refusing code says so. Anything else may have reached
 * the provider before its answer was lost — a network failure above all, but
 * also a protocol error on an answer that could not be read, or an error
 * without a code. The desktop hands every error over with its code, and so
 * does the phone's Android module (`hostCoded`, TODO B9); on iOS the code is
 * lost on the way to JavaScript (TODO "iPhone: verliert Expo den
 * Fehlercode?"), so there only a token reads. Those are never taken as
 * "nothing happened": a caller that undoes on the strength of it would undo
 * half of a write that went through.
 */
export function writeNeverLanded(err: unknown): boolean {
  // Something stands that could not be taken back, whatever code carried it.
  if (eventWriteLeftover(err)) return false;
  if (eventWriteRefusal(err)) return true;
  const code = codedError(err)?.code;
  return code != null && REFUSED_CODES.has(code);
}

/**
 * What a failed request of a save becomes when an earlier request of the same
 * save had landed (decision 277): never an error a surface reads as "nothing
 * was changed", and never one that keeps an editor open whose save would
 * write it twice. Whatever the cause, the change stands in part: a busy
 * provider as `partly-saved: <step>`, any other cause behind the step with
 * its code and text (`partly-saved: <step> <code>: <text>`, Toni 2026-12-16),
 * so a surface says why in words. A task's status request is `status`, which
 * `writeStatusLanded` reads; the surfaces name the part of the steps
 * `PARTLY_SAVED_PART_KEYS` knows. What already says something stands (a
 * leftover) stays as it is, under `network` — except a save made in part
 * under a step that carries OTHER items' writes ({@link OTHER_ITEMS_STEPS}),
 * which is said under that step, with its cause. The same rule as
 * `cal_core::Error::after_landed` otherwise, for the saves a surface sends as
 * several calls (a move's subtasks after their parent, a cascade); both read
 * the `after_landed` rows of `writeOutcome.json`. The cause rides in the text,
 * not the code: on iOS no host error reaches JavaScript with its code (TODO
 * "iPhone: verliert Expo den Fehlercode?"); an error without one keeps its
 * text alone.
 */
export function afterLanded(err: unknown, step: string): CodedError {
  // A refusal beside a write that may have landed: an earlier part of this
  // save stands, so the change stands in part, and the refusal is its
  // certain reason ("Prüfe, was angekommen ist" covers the other).
  const both = refusedBesideMayStand(err);
  if (both) return afterLanded(both.refused, step);
  if (isProviderBusy(err)) return { code: 'network', message: partlySavedAt(step, null) };
  const message = errorMessageText(err);
  const leftover = eventWriteLeftover(err);
  if (leftover) return otherItemsPartlySaved(leftover, step) ?? { code: 'network', message };
  const code = codedError(err)?.code;
  return { code: 'network', message: partlySavedAt(step, code == null ? { message } : { code, message }) };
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
 * error before it is wrapped, as both check-off paths do. The core never
 * wraps another item's save, so `cal_core::Error::after_landed` keeps a
 * leftover's step, and the shared rows use a step of its own.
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
 * Both, as one error: its code and text are those of the write that may have
 * landed, so every reader that knows only those (`writeNeverLanded`,
 * `writeStatusLanded`, `isProviderBusy`) reads "something may stand", never
 * "nothing was changed"; the sentences read both (TODO B14, from review
 * round 2 of #309).
 */
function besideMayStand(step: string, refused: unknown, mayStand: unknown): CodedError {
  const both: RefusedBesideMayStand = { step, refused, mayStand };
  return Object.assign(
    { code: 'network', message: errorMessageText(mayStand) },
    { refusedBesideMayStand: both },
  );
}

/** Another item's save made in part, said under `step` with its cause when
 *  `step` carries other items' writes; else `null`. */
function otherItemsPartlySaved(
  leftover: NonNullable<ReturnType<typeof eventWriteLeftover>>,
  step: string,
): CodedError | null {
  return leftover.leftover === 'partly-saved' && OTHER_ITEMS_STEPS.has(step)
    ? { code: 'network', message: partlySavedAt(step, leftover.cause) }
    : null;
}

/** A save made in part at `step`: busy without a cause, else the cause behind
 *  the step (`Error::after_landed`). */
function partlySavedAt(step: string, cause: { code?: string; message: string } | null): string {
  if (cause == null) return `partly-saved: ${step}`;
  return cause.code == null
    ? `partly-saved: ${step} ${cause.message}`
    : `partly-saved: ${step} ${cause.code}: ${cause.message}`;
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
 * The removal of an original after its copy landed — one occurrence moved to
 * another calendar or carved out of its series (decision 277). `true` when it
 * went; `false` when a busy provider kept the original: the copy stands, and
 * the caller says where the original stayed, as any move whose original
 * stayed does (`originalKeptSentence`) — doing it again would make a second
 * copy. Any other failure is a later step's, never "nothing was changed".
 */
export async function removeOriginalAfterCopy(
  step: string,
  remove: () => Promise<unknown>,
): Promise<boolean> {
  try {
    await remove();
    return true;
  } catch (err) {
    if (isProviderBusy(err)) return false;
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
  const leftover = eventWriteLeftover(mayStand);
  if (leftover) return otherItemsPartlySaved(leftover, step) ?? mayStand;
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
 * the save away (`partly-saved: <step>` without a cause, decision 277).
 */
export function metBusyProvider(err: unknown): boolean {
  if (saysBusy(err)) return true;
  const leftover = eventWriteLeftover(err);
  return leftover?.leftover === 'partly-saved' && leftover.cause == null;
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
 * so the rest of that lane is held back and counts as not written. Other
 * lanes go on. Without `laneOf` every item is in one lane. A write that left
 * its item alone says so ({@link LEFT_ALONE}). What landed comes back, and the failure reads as {@link failureOfWrites} says — never
 * "nothing was changed" while another write landed or may have. Where the
 * busy provider held writes back, its failure is said first: the rest was
 * never tried, and "try again later" is what to say about it. `null` when
 * every write landed.
 */
export async function writeAll<T>(
  step: string,
  items: readonly T[],
  write: (item: T) => Promise<unknown>,
  { laneOf = () => '' }: { laneOf?: (item: T) => string } = {},
): Promise<{ landed: T[]; failure: unknown }> {
  const landed: T[] = [];
  const failures: unknown[] = [];
  // The busy failure that closed each lane.
  const closed = new Map<string, unknown>();
  let heldBack: { err: unknown } | null = null;
  for (const item of items) {
    const lane = laneOf(item);
    if (closed.has(lane)) {
      heldBack ??= { err: closed.get(lane) };
      continue;
    }
    try {
      if ((await write(item)) !== LEFT_ALONE) landed.push(item);
    } catch (err) {
      failures.push(err);
      if (metBusyProvider(err)) closed.set(lane, err);
    }
  }
  if (failures.length === 0) return { landed, failure: null };
  const lead = heldBack?.err;
  const said =
    heldBack == null ? failures : [lead, ...failures.filter((err) => err !== lead)];
  return { landed, failure: failureOfWrites(step, said, landed.length > 0) };
}

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * What to tell the user about a failed event write.
 *
 * In order: a refusal token in the message; a plain "forbidden" from a
 * provider that gave no token; a conflict, which means the copy on the server
 * moved on; anything else keeps today's `code: message`, so nothing is ever
 * swallowed.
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
  const refusal = eventWriteRefusal(err);
  if (refusal) return refusalSentence(refusal, t);
  const known = codedError(err);
  if (known?.code === 'forbidden') {
    return t('dialogs.event.writeError.forbidden', { detail: errorMessageText(err) });
  }
  if (known?.code === 'conflict') {
    return t('dialogs.event.writeError.changedOnServer');
  }
  // The provider cannot do this at all (an iCal subscription, a Webex
  // account without a personal room): said in words with its explanation,
  // as for "forbidden", without the bare code in front.
  if (known?.code === 'unsupported') {
    return t('dialogs.event.writeError.unsupported', { detail: errorMessageText(err) });
  }
  const text = errorMessageText(err);
  // A host error with no text (a provider's 404 with an empty body) reads as
  // its code, never as nothing.
  if (known) return text.trim() === '' ? withoutText(err) : `${known.code}: ${text}`;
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
  if (leftover?.cause) {
    return t('dialogs.event.writeError.reason.partlySavedBecause', {
      reason: causeReason(leftover.cause, t),
    });
  }
  if (leftover) return t(LEFTOVER_REASON_KEYS[leftover.leftover]);
  const refusal = eventWriteRefusal(err);
  if (refusal) {
    // A series taken back because its steps took too long, or because the
    // provider was busy, says so (decisions 213, 276), as its sentence does.
    if (refusal.refusal === 'deletions-not-kept') {
      const { why } = stepDetail(refusal.detail);
      if (why === OUT_OF_TIME) return t('dialogs.event.writeError.reason.deletionsNotKeptTime');
      if (why === PROVIDER_BUSY) return t('dialogs.event.writeError.reason.deletionsNotKeptBusy');
    }
    return t(REFUSAL_REASON_KEYS[refusal.refusal], refusalVars(refusal));
  }
  const known = codedError(err);
  if (known?.code === 'forbidden') {
    return t('dialogs.event.writeError.reason.forbidden', { detail: errorMessageText(err) });
  }
  if (known?.code === 'conflict') {
    return t('dialogs.event.writeError.reason.changedOnServer');
  }
  if (known?.code === 'unsupported') {
    return t('dialogs.event.writeError.reason.unsupported', { detail: errorMessageText(err) });
  }
  // Any other kind in words, with the provider's own text behind it: never
  // "auth: …" in the middle of a sentence (Toni, 2026-12-16).
  const worded = known ? CODE_REASON_KEYS[known.code] : undefined;
  if (worded) {
    const detail = errorMessageText(err).trim();
    return detail === '' ? t(worded) : `${t(worded)} (${detail})`;
  }
  // A code of the host's own (`invitation_file`, a file the desktop could
  // not save; a sync step's, `invitation_no_reply_address` on the phone) has
  // no words: its text alone, still no code in the middle of a sentence; its
  // code only where it has no text, never nothing.
  if (known && !exceptionsLossOf(err)) {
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
  return leftover?.leftover === 'partly-saved' && leftover.cause
    ? causeReason(leftover.cause, t)
    : null;
}

/** The reason a save made in part gives for its cause. A cause without a
 *  known code reads as its text, as any error without one does. */
function causeReason(cause: { code?: string; message: string }, t: Translate): string {
  return eventWriteFailureReason(
    cause.code ? { code: cause.code, message: cause.message } : cause.message,
    t,
  );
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
 * could not all be deleted again (decision 203) says why in words — a machine
 * reason never reaches the reader — and, where an invitation may have gone
 * out, that its cancellation went too (212).
 */
function refusalSentence(
  refusal: { refusal: WriteRefusal; key: string; detail: string },
  t: Translate,
): string {
  if (refusal.refusal !== 'deletions-not-kept') {
    return t(refusal.key, refusalVars(refusal));
  }
  const { invited, why } = stepDetail(refusal.detail);
  const sentence =
    why === OUT_OF_TIME
      ? t('dialogs.event.writeError.deletionsNotKeptTime')
      : why === PROVIDER_BUSY
        ? t('dialogs.event.writeError.deletionsNotKeptBusy')
        : t(refusal.key);
  return invited ? `${sentence} ${t('dialogs.event.writeError.invitationsCancelledToo')}` : sentence;
}

/**
 * What a refusal's sentence is filled with: its detail, and for a zone a
 * calendar cannot store (decision 98a) the zone's city. Its detail is the
 * canonical zone name and a word for the log, `America/Vancouver
 * not-on-server`; a screen reader reads "Vancouver", not the slashes.
 */
export function refusalVars(refusal: { refusal: WriteRefusal; detail: string }): {
  detail: string;
  city?: string;
} {
  if (refusal.refusal !== 'series-zone-not-storable') return { detail: refusal.detail };
  const zone = refusal.detail.split(/\s+/)[0] ?? '';
  return { detail: refusal.detail, city: zoneCityText(zone) };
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
  if (leftover.cause) {
    const reason = causeReason(leftover.cause, t);
    return part
      ? t('dialogs.event.writeError.partlySavedWithoutBecause', { part, reason })
      : t('dialogs.event.writeError.partlySavedBecause', { reason });
  }
  return part
    ? t('dialogs.event.writeError.partlySavedWithout', { part })
    : t(leftover.key);
}

/** A leftover's sentence, and where the invitees may have heard of the write,
 *  that they may hold an invitation (228). */
function leftoverSentence(
  leftover: NonNullable<ReturnType<typeof eventWriteLeftover>>,
  t: Translate,
): string {
  const sentence =
    leftover.leftover === 'partly-saved' ? partlySavedSentence(leftover, t) : t(leftover.key);
  return leftover.invited
    ? `${sentence} ${t('dialogs.event.writeError.invitationsMayHaveGone')}`
    : sentence;
}
