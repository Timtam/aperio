import { isProviderOverride, occurrenceIsoOf, overrideIdFor, seriesIdOf } from './recurrence';
import type { CalendarEvent, MeetingToo } from './types';

/**
 * The question before removing the meeting Aperio created or took over for an
 * event: removing takes it out of the event and deletes it at the provider —
 * a personal room only comes off the event, as the provider cannot delete
 * it, and the binding does not say which it is, so the question names both
 * (Toni, 2026-11-30: "Meeting entfernen"). `null` where the event holds no
 * meeting of ours: taking one over or creating one asks nothing.
 * `service` is the provider's short name (`kind_short_name`, "Webex").
 * `ofSeries`: asked from one date, but the meeting is that of all of them.
 */
export function removeMeetingQuestion(input: {
  owned: boolean;
  service?: string | null;
  ofSeries?: boolean;
}): { key: string; values: Record<string, string> } | null {
  if (!input.owned) return null;
  const service = input.service?.trim();
  const key = input.ofSeries
    ? 'conferencing.removeSeriesMeetingQuestion'
    : 'conferencing.removeMeetingQuestion';
  return service ? { key: `${key}Named`, values: { service } } : { key, values: {} };
}

/** The meeting that can go with the event it belongs to, as the question names it. */
export interface MeetingQuestion {
  /** The provider's short name ("Webex"). */
  service: string;
  /** Aperio made it, so that it goes too is the likely answer; one taken over may
   *  still be somebody's. */
  preselected: boolean;
  /** The provider of the meeting tells the guests itself that it is off. */
  tellsGuests: boolean;
  /** How many more meetings go with the whole series: dates can have their own. */
  more: number;
  /** What has to be deleted for the meeting to go, where the dialog asks that too: the
   *  whole series, or also just the date, which has a meeting of its own. */
  goesWith?: 'series' | 'date_or_series';
}

/** What of a series is to be deleted: all of it, the one date, or what the dialog that
 *  asks about the meeting asks as well. */
export type MeetingReach = 'series' | 'occurrence' | 'asked';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * What the deletion of an event asks about its meeting, `null` where there is none
 * Aperio could delete with it. The meeting of a series does not go with one date of it.
 * Read before the question opens, and only from what this
 * device knows. A read that fails asks nothing: the event goes, its meeting stays.
 */
export function meetingTooReader(from: {
  ask: (request: { event_id: string; calendar_id: string }) => Promise<MeetingToo | null>;
  accounts: () => Promise<
    readonly { id: string; adapter_kind: string; kind_short_name?: string | null }[]
  >;
  warn: (err: unknown) => void;
}): (event: CalendarEvent, reach?: MeetingReach) => Promise<MeetingQuestion | null> {
  return async (event, reach = 'series') => {
    try {
      const date = reach === 'series' ? null : dateIdOf(event);
      const ask = (event_id: string) =>
        from.ask({ event_id, calendar_id: event.calendar_id });
      const [ofDate, ofSeries] = await Promise.all([
        date == null ? null : ask(date),
        reach === 'occurrence' && date != null ? null : ask(seriesIdOf(event)),
      ]);
      const found = ofDate ?? ofSeries;
      if (!found) return null;
      const account = (await from.accounts()).find(({ id }) => id === found.account_id);
      if (!account) return null;
      return {
        service: account.kind_short_name?.trim() || account.adapter_kind,
        preselected: found.preselected && (ofSeries?.preselected ?? true),
        tellsGuests: found.tells_guests || (ofSeries?.tells_guests ?? false),
        more: ofSeries?.more ?? 0,
        ...(reach === 'asked' && date != null
          ? { goesWith: ofDate ? 'date_or_series' : 'series' }
          : {}),
      };
    } catch (err) {
      from.warn(err);
      return null;
    }
  };
}

/** The id of the one date `event` is of its series, `null` where it is none. */
function dateIdOf(event: CalendarEvent): string | null {
  if (isProviderOverride(event)) return event.id;
  const slot = occurrenceIsoOf(event);
  return slot == null ? null : overrideIdFor(seriesIdOf(event), slot);
}

const CHOICE_LABEL = {
  series: 'dialogs.meetingToo.labelSeries',
  date_or_series: 'dialogs.meetingToo.labelDateOrSeries',
};

/** What a yes brings with it beyond the one meeting. */
function meetingTooNotes({ service, tellsGuests, more }: MeetingQuestion, t: Translate): string[] {
  return [
    ...(more > 0 ? [t('dialogs.meetingToo.more', { count: more })] : []),
    ...(tellsGuests ? [t('dialogs.meetingToo.tellsGuests', { service })] : []),
  ];
}

/** The checkbox that takes the meeting along. */
export function meetingTooChoice(
  meeting: MeetingQuestion,
  t: Translate,
): { label: string; note?: string } {
  const { service, goesWith } = meeting;
  const note = meetingTooNotes(meeting, t).join(' ');
  return {
    label: t(goesWith ? CHOICE_LABEL[goesWith] : 'dialogs.meetingToo.label', { service }),
    ...(note ? { note } : {}),
  };
}

/** The same as a question of its own, where a dialog has no room for a checkbox. */
export function meetingTooMessage(
  meeting: MeetingQuestion,
  title: string,
  t: Translate,
): string {
  const { service, preselected } = meeting;
  const asks = t(preselected ? 'dialogs.meetingToo.made' : 'dialogs.meetingToo.linked', {
    title,
    service,
  });
  return [asks, ...meetingTooNotes(meeting, t)].join(' ');
}
