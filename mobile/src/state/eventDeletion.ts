import { eventDeletions } from '@aperio/shared';

import {
  addEventExdate,
  deleteEvent,
  getEventById,
  getSeriesRows,
  invitationSeriesRows,
  updateEvent,
} from '../api/calendar';
import { logLine } from '../api/logs';
import { meetingToo } from './meetingToo';

/** The deletions of events the user asks for, and what they offer to send
 *  (`eventDeletions`): `confirmDeleteEvent` makes them, and
 *  `InvitationSendOfferHost` listens once and opens the send screen. */
export const {
  onInvitationSendOffer,
  deleteEventByUser,
  skipOccurrenceByUser,
  meetingOfFollowing,
  deleteThisAndFuture,
} = eventDeletions({
  event: getEventById,
  seriesRows: getSeriesRows,
  invitationRows: invitationSeriesRows,
  meetingToo,
  remove: deleteEvent,
  skip: addEventExdate,
  update: (event) => updateEvent(event),
  warn: (what, err) => void logLine('warn', `${what}: ${String(err)}`),
});
