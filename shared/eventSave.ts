// Saving what an editor holds of an event (`host_core::event_edit`), and what is asked once
// that stands: whether the other copies of the appointment follow, and whether its guests
// get a file.

import { acting, type Became } from './acting';
import type { FieldClock } from './clockFields';
import type { Waits } from './eventActions';
import type { HeldCheck, ImportInto } from './fileImport';
import type { EditedEvent } from './generated/EditedEvent';
import type { EditedRepeat } from './generated/EditedRepeat';
import type { EventSaved } from './generated/EventSaved';
import type { EventToSave } from './generated/EventToSave';
import type { EventWritten } from './generated/EventWritten';
import type { FromFile } from './generated/FromFile';
import type { ImportedEvent } from './generated/ImportedEvent';
import type { CarryScope } from './groupCarry';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import {
  occurrenceUpdateOffer,
  sendsAfterSave,
  type InvitationSendOffer,
} from './invitationSend';
import { leavesItsSeries } from './movedOriginals';
import { openedCopy } from './occurrenceWrite';
import { isSeriesOccurrence, localTimeZone, seriesIdOf } from './recurrence';
import type { RuleSetAt } from './ruleSetAt';
import { noteSavedEvent } from './savedEventIds';
import { seriesZoneChanged, zoneMoveOf, type ZoneAnswer, type ZoneMove } from './seriesZoneForm';
import type { Asker } from './steps';
import type { CalendarEvent } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type { EventSaved, EventWritten };

/** When an edited event takes place, and in which zones it is saved. */
export type EditedTimes = Pick<EditedEvent, 'start' | 'end' | 'tzid' | 'end_tzid'>;

/** An editor's event as it goes to be saved. */
export type EventInEditor = Omit<EventToSave, 'device' | 'language'>;

/** The question before a save, which names all it loses. */
export const SAVE_QUESTION = 'save';

/** How an editor's form says that its event repeats. */
export interface RepeatForm {
  rrule: string | null;
  exceptions: string[] | null;
  /** The zone chosen for it here, and what it became there. */
  ruleClock: { tzid: string | null } | null;
  zoneAnswer: ZoneAnswer | null;
  /** When the open occurrence begins since then. */
  zoneBaseline: string | null;
  /** The start the rule was set at, as the form's scope reads it, and how it was noted. */
  setAt: string | null;
  ruleSetAt: RuleSetAt | null;
}

/** `form` as it is saved. */
export function editedRepeat(form: RepeatForm): EditedRepeat {
  const { rrule, exceptions, ruleClock, zoneAnswer, zoneBaseline, setAt, ruleSetAt } = form;
  return {
    rrule,
    exceptions,
    clock: ruleClock && { tzid: ruleClock.tzid },
    answer: zoneAnswer,
    occurrence_start: zoneBaseline,
    set: setAt !== null && ruleSetAt !== null ? { at: setAt, all_day: ruleSetAt.allDay } : null,
  };
}

/** The zone a field was typed in; `null` for this device's. */
export function zoneOfField(clock: FieldClock): string | null {
  return clock.kind === 'device' ? null : (clock.tzid ?? 'UTC');
}

/** An event from a file, as it goes into the calendar chosen; `null` while that is still
 *  being found out. */
export function fromFile(
  event: ImportedEvent,
  into: ImportInto | null,
  held: HeldCheck,
): FromFile | null {
  if (into?.kind === 'checking' || held.status === 'checking') return null;
  const isHeld = held.status === 'known' ? (held.held.has(0) ? 'yes' : 'no') : held.status;
  return { event, into: into?.kind ?? 'new', held: isHeld };
}

/** Save what an editor holds; `null` where you did not agree to what that loses. */
export async function saveEvent(
  event: EventInEditor,
  t: Translate,
  language: string,
  asker: Asker,
  waits: Waits<EventSaved>,
): Promise<Became<EventSaved> | null> {
  const { opened, edited } = event;
  const shown = opened?.shown;
  const saving: EventToSave = {
    ...event,
    opened: opened && { ...opened, shown: openedCopy(opened.shown) },
    device: localTimeZone(),
    language,
  };
  const goesElsewhere = shown != null && shown.calendar_id !== edited.calendar_id;
  const readsSeries = goesElsewhere || opened?.scope === 'this_and_future';
  const told = await acting(t, language).asked((said, inSteps) => {
    const call = () => hostCall('save_event', { event: saving, said });
    if (said.go) return waits.write(inSteps, call);
    return readsSeries ? waits.read(call) : call();
  }, asker);
  const written = told?.answer?.written;
  if (written?.part === 'new') {
    noteUsed('calendars', edited.calendar_id);
  } else if (shown && (written?.part === 'whole' || written?.part === 'from_first')) {
    const { calendar_id } = shown;
    noteSavedEvent({ id: seriesIdOf(shown), calendar_id }, written.saved);
  } else if (shown && written?.head) {
    const { calendar_id } = shown;
    noteSavedEvent({ id: seriesIdOf(shown), calendar_id }, written.head);
  }
  return told;
}

/** What is offered to the other copies of a saved appointment. */
export interface CarryOffer {
  /** What stood there, and what was made of it. */
  before: CalendarEvent;
  edited: CalendarEvent;
  scope: CarryScope;
  occurrence: string | null;
  zoneMove: ZoneMove | null;
}

/** What is asked after a save, one after the other. */
export interface AfterSave {
  carry: CarryOffer | null;
  send: InvitationSendOffer<CalendarEvent> | null;
}

/**
 * What to ask once `written` stands. `row` is what the editor was opened on: what goes to the
 * guests is made from the series that has it.
 */
export function afterSave(
  { part, sent, saved, stood, occurrence }: EventWritten,
  { opened, edited }: EventInEditor,
  row: CalendarEvent | null,
): AfterSave {
  if (opened == null || row === null || stood === null) {
    return { carry: null, send: sendsAfterSave(saved, null) };
  }
  const slot = occurrence && new Date(occurrence).toISOString();
  const carry = (before: CalendarEvent, scope: CarryScope, zoneMove: ZoneMove | null = null) => ({
    before,
    edited: sent,
    scope,
    occurrence: slot,
    zoneMove,
  });
  switch (part) {
    case 'occurrence': {
      const zones = { tzid: sent.tzid ?? null, end_tzid: sent.end_tzid ?? null };
      const stays = isSeriesOccurrence(saved);
      return {
        carry: carry(stood, 'occurrence'),
        send: occurrenceUpdateOffer(saved, stood, stays, row, slot, zones),
      };
    }
    case 'of_its_own': {
      // The guests of the series hear of the gap first, once there is one, and then of the
      // event that stands for it.
      const invites = sendsAfterSave(saved, null);
      const hasGuests = row.invites_by_file === true && row.attendees.length > 0;
      const tells = hasGuests && leavesItsSeries(saved);
      return {
        carry: carry(stood, 'occurrence'),
        send: tells ? { event: row, offer: 'update', then: invites } : invites,
      };
    }
    default: {
      const answer = edited.repeat.answer ?? null;
      const zoneMove = zoneMoveOf(stood, sent, answer);
      // The core was not asked how the copies take that zone: they would get the times
      // without it (137a). A new part without one was in a calendar that keeps none.
      const isUnasked =
        zoneMove === null &&
        seriesZoneChanged(stood, sent) &&
        (part !== 'rest' || edited.repeat.clock != null);
      if (part === 'rest') {
        // Against what the editor showed: its provider may have moved that occurrence.
        const offer = carry(opened.shown, 'future', zoneMove);
        return { carry: isUnasked ? null : offer, send: null };
      }
      const offer = carry(stood, part === 'from_first' ? 'future' : 'series', zoneMove);
      return { carry: isUnasked ? null : offer, send: sendsAfterSave(saved, stood) };
    }
  }
}
