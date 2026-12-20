import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { describe, expect, it } from 'vitest';

/**
 * The screens that say a host error say it through the shared readers (stage
 * 2-3c), on both shells: `errorMessage` where the error stands alone,
 * `writeErrorMessage` for a write that does, `writeFailureSentence` where a
 * sentence of the screen frames it. A raw read of its text said "[object
 * Object]" for a desktop command error, Expo's English sentence in front of
 * the phone's, and a code in the middle of a sentence; once a core error
 * travels as its JSON object (stage 2-3d) it would say the JSON. The phone
 * has no test runner and its screens no renderer here, so the sources are
 * read: each file says every error it shows through its reader, as many
 * times as it has places that show one, and reads no error's text by hand.
 * The readers themselves are pinned in `errors.test.ts` and
 * `eventWriteError.test.ts`.
 */
const SITES: [file: string, reader: RegExp, places: number][] = [
  ['src/components/ColorLabelsPanel.tsx', /writeErrorMessage\(err, t\)/g, 1],
  ['src/components/ColorPickerModal.tsx', /writeErrorMessage\(err, t\)/g, 1],
  ['src/components/DayLogDialog.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 2],
  ['src/components/DayMarkersPanel.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 1],
  ['src/state/useDayMarkers.ts', /(?<![A-Za-z])errorMessage\(err\)/g, 1],
  ['src/components/SignaturesPanel.tsx', /writeErrorMessage\(err, t\)/g, 2],
  ['src/components/SendInvitationDialog.tsx', /writeFailureSentence\(/g, 1],
  ['src/components/CalendarReplyToField.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 1],
  ['mobile/src/screens/DayMarkersScreen.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 5],
  ['mobile/src/components/DayLogDialog.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 2],
  ['mobile/src/screens/SendInvitationModal.tsx', /writeFailureSentence\(/g, 1],
  ['mobile/src/components/CalendarReplyToField.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 1],
  ['mobile/src/screens/GeneralSettingsScreen.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 1],
  ['mobile/src/screens/LogsScreen.tsx', /(?<![A-Za-z])errorMessage\(err\)/g, 2],
];

/** An error's text read by hand: its message under any name or cast, the
 *  whole error as a string, its code spelled into a sentence. */
const RAW = [/\.message\b/, /\bString\((err|error|e)\)/, /\$\{err\.code\}/];

describe('a screen that says a host error', () => {
  it.each(SITES)('%s says it through %s, at each of its places', (file, reader, places) => {
    const source = readFileSync(resolve(process.cwd(), file), 'utf8');
    expect(source.match(reader)?.length ?? 0, file).toBe(places);
    for (const raw of RAW) expect(source, `${file} reads ${raw}`).not.toMatch(raw);
  });
});
