import { seriesIdOf } from './recurrence';
import type { CalendarEvent, MeetingToo } from './types';

/**
 * The question before removing the meeting Aperio created or took over for an
 * event: removing takes it out of the event and deletes it at the provider —
 * a personal room only comes off the event, as the provider cannot delete
 * it, and the binding does not say which it is, so the question names both
 * (Toni, 2026-11-30: "Meeting entfernen"). `null` where the event holds no
 * meeting of ours: taking one over or creating one asks nothing.
 * `service` is the provider's short name (`kind_short_name`, "Webex").
 */
export function removeMeetingQuestion(input: {
  owned: boolean;
  service?: string | null;
}): { key: string; values: Record<string, string> } | null {
  if (!input.owned) return null;
  const service = input.service?.trim();
  return service
    ? { key: 'conferencing.removeMeetingQuestionNamed', values: { service } }
    : { key: 'conferencing.removeMeetingQuestion', values: {} };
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
}

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * What the deletion of an event asks about its meeting, `null` where there is none
 * Aperio could delete with it. Read before the question opens, and only from what this
 * device knows. A read that fails asks nothing: the event goes, its meeting stays.
 */
export function meetingTooReader(from: {
  ask: (request: { event_id: string; calendar_id: string }) => Promise<MeetingToo | null>;
  accounts: () => Promise<
    readonly { id: string; adapter_kind: string; kind_short_name?: string | null }[]
  >;
  warn: (err: unknown) => void;
}): (event: CalendarEvent) => Promise<MeetingQuestion | null> {
  return async (event) => {
    try {
      const found = await from.ask({
        event_id: seriesIdOf(event),
        calendar_id: event.calendar_id,
      });
      if (!found) return null;
      const account = (await from.accounts()).find(({ id }) => id === found.account_id);
      if (!account) return null;
      return {
        service: account.kind_short_name?.trim() || account.adapter_kind,
        preselected: found.preselected,
        tellsGuests: found.tells_guests,
      };
    } catch (err) {
      from.warn(err);
      return null;
    }
  };
}

/** The checkbox that takes the meeting along; `series` where the dialog still asks how
 *  much of a series goes, as only the whole series takes its meeting. */
export function meetingTooChoice(
  { service, tellsGuests }: MeetingQuestion,
  { series = false }: { series?: boolean },
  t: Translate,
): { label: string; note?: string } {
  return {
    label: t(series ? 'dialogs.meetingToo.labelSeries' : 'dialogs.meetingToo.label', { service }),
    ...(tellsGuests ? { note: t('dialogs.meetingToo.tellsGuests', { service }) } : {}),
  };
}

/** The same as a question of its own, where a dialog has no room for a checkbox. */
export function meetingTooMessage(
  { service, preselected, tellsGuests }: MeetingQuestion,
  title: string,
  t: Translate,
): string {
  const asks = t(preselected ? 'dialogs.meetingToo.made' : 'dialogs.meetingToo.linked', {
    title,
    service,
  });
  return tellsGuests ? `${asks} ${t('dialogs.meetingToo.tellsGuests', { service })}` : asks;
}
