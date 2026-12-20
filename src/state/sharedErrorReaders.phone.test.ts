import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { describe, expect, it } from 'vitest';

/**
 * The screens that say a host error say it through the shared readers (stage
 * 2-3c), on both shells: `errorMessage` where the error stands alone,
 * `writeFailureSentence` where a sentence of the screen frames it. A raw read
 * of its text said "[object Object]" for a desktop command error, Expo's
 * English sentence in front of the phone's, and a code in the middle of a
 * sentence; once a core error travels as its JSON object (stage 2-3d) it
 * would say the JSON. The phone has no test runner and its screens no
 * renderer here, so the sources are read; the readers themselves are pinned
 * in `errors.test.ts` and `eventWriteError.test.ts`.
 */
const SITES: [file: string, reader: string][] = [
  ['src/components/ColorLabelsPanel.tsx', 'errorMessage(err)'],
  ['src/components/ColorPickerModal.tsx', 'errorMessage(err)'],
  ['src/components/DayLogDialog.tsx', 'errorMessage(err)'],
  ['src/components/DayMarkersPanel.tsx', 'errorMessage(err)'],
  ['src/state/useDayMarkers.ts', 'errorMessage(err)'],
  ['src/components/SignaturesPanel.tsx', 'errorMessage(err)'],
  ['src/components/SendInvitationDialog.tsx', 'writeFailureSentence('],
  ['mobile/src/screens/DayMarkersScreen.tsx', 'errorMessage(err)'],
  ['mobile/src/components/DayLogDialog.tsx', 'errorMessage(err)'],
  ['mobile/src/screens/SendInvitationModal.tsx', 'writeFailureSentence('],
];

/** A caught error's text read by hand. */
const RAW = [/\berr\.message\b/, /\bString\(err\)/, /\$\{err\.code\}/];

describe('a screen that says a host error', () => {
  it.each(SITES)('%s says it through %s', (file, reader) => {
    const source = readFileSync(resolve(process.cwd(), file), 'utf8');
    expect(source).toContain(reader);
    for (const raw of RAW) expect(source, `${file} reads ${raw}`).not.toMatch(raw);
  });
});
