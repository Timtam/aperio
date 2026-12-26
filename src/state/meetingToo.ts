import { meetingTooReader } from '@aperio/shared';

import { listAccounts, meetingBeforeDeletion } from '../api/client';

/** The meeting the deletion of an event can take along, for the question before it. */
export const meetingToo = meetingTooReader({
  ask: meetingBeforeDeletion,
  accounts: () => listAccounts(),
  warn: (err) => console.warn('reading the meeting of an event to delete failed', err),
});
