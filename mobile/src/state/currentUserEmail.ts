import { currentUserEmails } from '@aperio/shared';

import { calendarCurrentUserEmail } from '../api/calendar';

/** The connected account's email for a calendar, asked once (`currentUserEmails`). */
export const resolveCalendarUserEmail = currentUserEmails(calendarCurrentUserEmail);
