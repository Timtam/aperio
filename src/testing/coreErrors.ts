// Core errors as the hosts hand them over, for tests.
//
// A core error crosses both hosts as its object (`cal_core::WriteError`), the
// JSON of it in the message (stage 2-3d of DESIGN-write-operations.md): in
// the desktop's command error beside the code of its kind, and on the phone
// behind Expo's sentence, in an `Error` that carries the code on Android and
// may not on iOS. `Facts` builds the object the way the core does
// (`cal_core::Error`'s constructors); `coreError`, `androidError` and
// `iosError` hand it over in each host's shape. Their message is the
// object's JSON as TypeScript writes it, which the core reads alike, but not
// byte for byte what `Error::shell_message` writes: a test compares what a
// surface reads (`writeErrorOf`, `codeOf`, {@link rejectionOf}), never the
// message. No test spells a core error's message by hand:
// `src/state/noMarkerText.test.ts` keeps the words the surfaces once parsed
// out of every literal, at its start, behind Expo's words or behind a code.

import {
  codeOf,
  writeErrorOf,
  type BusyDetail,
  type BusyReach,
  type ErrorClass,
  type ExceptionsLoss,
  type ReadRefusal,
  type WriteError,
  type WriteRefusal,
} from '@aperio/shared';

/** A step-wise run's reason and invitees, and the wait the provider named. */
interface StepWise {
  invited?: boolean;
  /** The wait in whole seconds (`wait_ms` / 1000). */
  waitSecs?: number;
}

/** `facts` with the wait and the invitees where a test names them. */
function stepWise(facts: WriteError, { invited = false, waitSecs }: StepWise): WriteError {
  return {
    ...facts,
    ...(waitSecs != null ? { wait_ms: waitSecs * 1000 } : {}),
    ...(invited ? { invited: true } : {}),
  };
}

/** The objects a core error crosses as, built as `cal_core::Error` builds them. */
export const Facts = {
  /** An error that says nothing beyond its kind and its text. */
  plain(kind: ErrorClass, detail = ''): WriteError {
    return detail === '' ? { class: kind } : { class: kind, detail };
  },

  /** A request never sent (`Error::unreached`). */
  unreached(detail: string): WriteError {
    return { class: 'unreached', detail };
  },

  /** A write refused for `refusal` (`Error::refused`), as an error of `kind`:
   *  the kind the path that met it gives it, `forbidden` where a test names
   *  none. An OS refusal is `refused('access-not-granted', what)`. */
  refused(refusal: WriteRefusal, detail = '', kind: ErrorClass = 'forbidden'): WriteError {
    return detail === '' ? { class: kind, refusal } : { class: kind, refusal, detail };
  },

  /** An update that would lose the occurrences `loss` counts
   *  (`Error::exceptions_would_be_lost`), as an error of `kind`. */
  exceptionsWouldBeLost(loss: ExceptionsLoss, kind: ErrorClass = 'forbidden'): WriteError {
    return { class: kind, refusal: 'exceptions-would-be-lost', loss };
  },

  /** A series' zone the calendar cannot store (`Error::series_zone_not_storable`):
   *  its canonical name and the word for the log, as an error of `kind`. */
  zoneNotStorable(zone: string, word: string, kind: ErrorClass = 'protocol'): WriteError {
    return { class: kind, refusal: 'series-zone-not-storable', zone, detail: word };
  },

  /** A read refused for `refusal` (`Error::read_refused`). */
  readRefused(refusal: ReadRefusal, detail: string, kind: ErrorClass = 'forbidden'): WriteError {
    return { class: kind, read_refusal: refusal, detail };
  },

  /** A busy provider (`Error::provider_busy_waiting`): its answer, how far it
   *  reaches, and the wait it named in whole seconds. */
  busy({
    detail = 'http-429',
    reach = 'account',
    waitSecs,
  }: { detail?: BusyDetail; reach?: BusyReach; waitSecs?: number } = {}): WriteError {
    return {
      class: 'forbidden',
      refusal: 'provider-busy',
      busy: { detail, reach },
      ...(waitSecs != null ? { wait_ms: waitSecs * 1000 } : {}),
    };
  },

  /** A save that stands in part at `step` (`Error::after_landed`), for
   *  `cause`: a busy provider's without its wait, as the core keeps it. */
  partlySaved(step: string, cause: WriteError): WriteError {
    const kept = { ...cause };
    if (kept.refusal === 'provider-busy') delete kept.wait_ms;
    return { class: 'network', leftover: 'partly-saved', step, cause: kept };
  },

  /** An online meeting whose create answer was lost, for `cause`
   *  (`Error::meeting_may_stand`). */
  meetingMayStand(cause: WriteError): WriteError {
    return { class: 'network', leftover: 'meeting-may-stand', cause };
  },

  /** A new series whose deletions could not all be kept, taken back
   *  (`Error::deletions_not_kept`). */
  deletionsNotKept(why: string, more: StepWise = {}): WriteError {
    return stepWise({ class: 'forbidden', refusal: 'deletions-not-kept', why }, more);
  },

  /** A new series that may stand (`Error::created_may_stand`). */
  createdMayStand(why: string, more: StepWise = {}): WriteError {
    return stepWise({ class: 'network', leftover: 'created-may-stand', why }, more);
  },
};

/** The code a core error's object reaches a surface under. */
function codeOfFacts(facts: WriteError): string {
  const code = codeOf(facts);
  if (code == null) throw new Error(`no code for ${JSON.stringify(facts)}`);
  return code;
}

/** A core error as the desktop's command error hands it over. */
export function coreError(facts: WriteError): { code: string; message: string } {
  return { code: codeOfFacts(facts), message: JSON.stringify(facts) };
}

/** A core error as a call to the phone's native module rejects with it on
 *  Android: Expo's sentence, the module's message behind it, and the code. */
export function androidError(facts: WriteError, call = 'updateTaskJson'): Error {
  return Object.assign(
    new Error(
      `Call to function 'CalFfi.${call}' has been rejected.\n\u2192 Caused by: ${JSON.stringify(facts)}`,
    ),
    { code: codeOfFacts(facts) },
  );
}

/** What a run rejected with, as a test compares it: its code and its core
 *  error's object, as a surface reads them, and the names of whatever else
 *  it carries beside its code and message (a move's rows, a refusal beside
 *  a write that may stand). */
export interface Rejection {
  code: string | null;
  error: WriteError | null;
  others: string[];
}

/** What `run` rejected with ({@link Rejection}); all empty where it
 *  resolved. */
export async function rejectionOf(run: unknown): Promise<Rejection> {
  const err = await Promise.resolve(run).then(
    () => null,
    (failure: unknown) => failure,
  );
  if (err == null) return { code: null, error: null, others: [] };
  const others =
    typeof err === 'object'
      ? Reflect.ownKeys(err)
          .filter((key) => key !== 'code' && key !== 'message' && key !== 'stack')
          .map(String)
      : [];
  return { code: codeOf(err), error: writeErrorOf(err), others };
}

/** What a run that rejected with the core error `facts` alone reads as
 *  ({@link rejectionOf}): its code, its object, nothing else. */
export function rejected(facts: WriteError): Rejection {
  return { code: codeOfFacts(facts), error: facts, others: [] };
}

/** A core error as a call to the phone's native module rejects with it on
 *  iOS, where Expo may drop the code: Expo's sentence and the module's
 *  message behind it. */
export function iosError(facts: WriteError, call = 'updateTaskJson'): Error {
  return new Error(
    `Calling the '${call}' function has failed\n\u2192 Caused by: ${JSON.stringify(facts)}`,
  );
}
