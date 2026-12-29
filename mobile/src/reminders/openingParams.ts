import { isBirthdayEventId, type EventOpening } from '@aperio/shared';

/** The parameters of the event editor for what a reminder opens (`tapOpens`). */
export const openingParams = (opening: EventOpening) => ({
  eventId: opening.event.id,
  calendarId: opening.event.calendar_id,
  occurrence: opening.occurrence ?? undefined,
  shownOccurrence: opening.shown_occurrence ?? undefined,
  initialScope: opening.scope ?? undefined,
  // The editor cannot read a birthday by its id.
  initialTitle: isBirthdayEventId(opening.event.id) ? opening.event.title : undefined,
});
