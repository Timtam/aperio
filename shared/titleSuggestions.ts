// What an earlier item fills into a new one (`earlier.ts` offers it): all but the day, which
// is what makes this a new entry.

/** The least a stored item needs to be offered again. */
export interface SuggestibleItem {
  id: string;
  title: string;
}

/** What an accepted EVENT offer fills in. Everything except when it happens. */
export interface EventPrefill {
  title: string;
  /** How long it lasts, in minutes — applied to whatever day the editor holds. */
  durationMinutes: number;
  all_day: boolean;
  location: string | null;
  description: string | null;
  /** The rule to repeat by, or null. Never the old series' exceptions. */
  rrule: string | null;
  color_label: string | null;
  reminders: R[];
  attendees: string[];
  calendar_id: string;
}

/** A reminder, as far as this module cares. */
type R = unknown;

/** The event fields this module reads. */
export interface PrefillableEvent extends SuggestibleItem {
  calendar_id: string;
  description: string | null;
  location: string | null;
  start: string;
  end: string;
  all_day: boolean;
  recurrence: { rrule: string; exceptions: string[] } | null;
  color_label: string | null;
  reminders: R[];
  attendees: string[];
}

/** RFC-5545 `UNTIL`, as an instant, or NaN when there is none. */
function untilMs(rrule: string): number {
  const m = /UNTIL=(\d{4})(\d{2})(\d{2})(?:T(\d{2})(\d{2})(\d{2})Z?)?/i.exec(rrule);
  if (!m) return Number.NaN;
  const [, y, mo, d, hh, mm, ss] = m;
  return hh == null
    ? Date.UTC(+y, +mo - 1, +d, 23, 59, 59, 999)
    : Date.UTC(+y, +mo - 1, +d, +hh, +mm, +ss);
}

/**
 * Everything an earlier event can lend a new one.
 *
 * The duration travels rather than the end instant, because the new event is
 * on a different day: an end lifted verbatim would land it in the past.
 *
 * The RRULE travels, but never its EXDATEs — those name instants of the OLD
 * series, and on a new one they would punch holes in days the user never
 * touched. A rule that has already ENDED does not travel either: a
 * `COUNT`-bounded one is fine (it counts from wherever it starts), but an
 * `UNTIL` in the past would create a series with nothing in it, which reads as
 * the app having silently dropped the repetition.
 */
export function eventPrefillFrom(
  source: PrefillableEvent,
  now: Date = new Date(),
): EventPrefill {
  const startMs = new Date(source.start).getTime();
  const endMs = new Date(source.end).getTime();
  const span =
    Number.isFinite(startMs) && Number.isFinite(endMs)
      ? Math.max(0, endMs - startMs)
      : 0;
  const rrule = source.recurrence?.rrule ?? null;
  const until = rrule ? untilMs(rrule) : Number.NaN;
  return {
    title: source.title,
    durationMinutes: Math.round(span / 60_000),
    all_day: source.all_day,
    location: source.location,
    description: source.description,
    rrule: rrule && (!Number.isFinite(until) || until > now.getTime()) ? rrule : null,
    color_label: source.color_label,
    reminders: source.reminders,
    attendees: source.attendees,
    calendar_id: source.calendar_id,
  };
}

/** What an accepted TASK offer fills in. Everything except when it is due. */
export interface TaskPrefill {
  title: string;
  list_id: string;
  description: string | null;
  priority: string;
  effort: string;
  color_label: string | null;
  reminders: R[];
  /** The stored recurrence, exactly as it came — the editors convert it with
   *  their own `fromBackend`, and re-encoding it here would be a second
   *  spelling of that. */
  recurrence: unknown;
  deadline_reminder_days: number | null;
}

/** The task fields this module reads. */
export interface PrefillableTask extends SuggestibleItem {
  list_id: string;
  description: string | null;
  priority: string;
  effort: string;
  color_label: string | null;
  reminders: R[];
  recurrence: unknown;
  deadline_reminder_days: number | null;
}

/**
 * Everything an earlier task can lend a new one.
 *
 * Not its dates, not its status, and not who it was assigned to: a task copied
 * from one that was assigned to a colleague would quietly put work on their
 * plate, which is not what "fill in the rest" means to anybody.
 */
export function taskPrefillFrom(source: PrefillableTask): TaskPrefill {
  return {
    title: source.title,
    list_id: source.list_id,
    description: source.description,
    priority: source.priority,
    effort: source.effort,
    color_label: source.color_label,
    reminders: source.reminders,
    recurrence: source.recurrence,
    deadline_reminder_days: source.deadline_reminder_days,
  };
}

/** A container an offer can be filled into, as far as these rules care. */
export interface OfferContainer {
  id: string;
  name: string;
  read_only: boolean;
}

/**
 * Where a filled-in NEW item goes.
 *
 * - `offer`: the offer's own container. It is known and takes new items.
 * - `pinned`: the caller keeps its own, because the user chose it.
 * - `readOnly`, `unknown`: the offer's container cannot take it. The editor
 *   keeps its own container and has to SAY so (decision 161): the offer named
 *   one container, and quietly using another is what made the editor look as
 *   if it had picked the top entry at random.
 * - `none`: the offer names no container; there is nothing to say.
 */
export type PrefillTarget =
  | { kind: 'offer'; id: string }
  | { kind: 'pinned' }
  | { kind: 'readOnly'; name: string }
  | { kind: 'unknown' }
  | { kind: 'none' };

export function prefillTarget(
  offerContainer: string | null | undefined,
  containers: readonly OfferContainer[],
  pinned: boolean,
): PrefillTarget {
  if (pinned) return { kind: 'pinned' };
  if (!offerContainer) return { kind: 'none' };
  const known = containers.find((c) => c.id === offerContainer);
  if (!known) return { kind: 'unknown' };
  if (known.read_only) return { kind: 'readOnly', name: known.name };
  return { kind: 'offer', id: known.id };
}

/**
 * Whether a quick-add's container picker outranks the offer's container
 * (decision 160): the user moved it AND left it on something other than the
 * default it showed.
 *
 * Moving alone is not a choice. A closed select fires a change on every arrow
 * key, so a screen-reader user who only listened through the calendars and
 * came back to the top had "chosen" the top calendar, and an accepted offer
 * then landed there instead of where the offer said.
 */
export function pickedOverOffer(
  moved: boolean,
  value: string,
  shownDefault: string | null | undefined,
): boolean {
  return moved && value !== (shownDefault ?? '');
}
