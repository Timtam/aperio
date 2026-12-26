import { meetingTooReader } from '@aperio/shared';

import { listAccounts } from '../api/accounts';
import { logLine } from '../api/logs';
import { meetingBeforeDeletion } from '../api/meetings';

/** The meeting the deletion of an event can take along, for the question before it.
 *  Mirrors the desktop. */
export const meetingToo = meetingTooReader({
  ask: meetingBeforeDeletion,
  accounts: () => listAccounts(),
  warn: (err) => {
    void logLine('warn', `reading the meeting of an event to delete failed: ${String(err)}`);
  },
});
