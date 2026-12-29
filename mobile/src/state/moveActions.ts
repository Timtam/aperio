import { eventAnew } from '@aperio/shared';

import {
  createEvent,
  detachOccurrence,
  getEventById,
  getWholeSeries,
  updateEvent,
} from '../api/calendar';

/** Moving, copying and duplicating an event (`eventAnew`): the Move/Copy screen and
 *  "Duplicate" in the calendar lists. */
export const { prepareWrite, moveOrCopyEvent } = eventAnew({
  getEventById,
  getWholeSeries,
  create: createEvent,
  update: updateEvent,
  detach: detachOccurrence,
});
