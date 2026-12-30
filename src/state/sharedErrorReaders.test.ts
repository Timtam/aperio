import { join } from 'node:path';
import { expect, it } from 'vitest';

import { errorsSaidIn } from '@aperio/shared/testing/errorReaders';

/** `shared/testing/errorReaders.ts` says why. */
const SITES = [
  ['components/ColorPickerModal.tsx', 'writeErrorMessage', 1],
  ['components/DayLogDialog.tsx', 'errorMessage', 2],
  ['components/DayMarkersPanel.tsx', 'errorMessage', 1],
  ['state/useDayMarkers.ts', 'errorMessage', 1],
  ['components/CalendarReplyToField.tsx', 'errorMessage', 1],
] as const;

it.each(SITES)('%s says an error through %s, at each of its places', (file, reader, places) => {
  expect(errorsSaidIn(join(__dirname, '..'), file, reader)).toEqual({ places, byHand: [] });
});
