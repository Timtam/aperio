import { eventDeletions } from '@aperio/shared';

import {
  addEventExdate,
  deleteEventById,
  getEventById,
  getSeriesRows,
  invitationSeriesRows,
  updateEvent,
} from '../api/client';
import { meetingToo } from './meetingToo';

/** The deletions of events the user asks for, and what they offer to send
 *  (`eventDeletions`); the dialog stack listens once. */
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
  remove: deleteEventById,
  skip: addEventExdate,
  update: (event) => updateEvent(event),
  warn: (what, err) => console.warn(what, err),
});
