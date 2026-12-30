import { join } from 'node:path';
import { expect, it } from 'vitest';

import { errorsSaidIn } from '@aperio/shared/testing/errorReaders';

/** `shared/testing/errorReaders.ts` says why. */
const SITES = [
  ['screens/DayMarkersScreen.tsx', 'errorMessage', 2],
  ['components/DayLogDialog.tsx', 'errorMessage', 2],
  ['components/CalendarReplyToField.tsx', 'errorMessage', 1],
  ['screens/LogsScreen.tsx', 'errorMessage', 2],
] as const;

it.each(SITES)('%s says an error through %s, at each of its places', (file, reader, places) => {
  expect(errorsSaidIn(join(__dirname, '..'), file, reader)).toEqual({ places, byHand: [] });
});
