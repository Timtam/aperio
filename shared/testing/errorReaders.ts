// The screens that say a host error say it through the shared readers (stage 2-3c):
// `errorMessage` where the error stands alone, `writeErrorMessage` for a write that does,
// `writeFailureSentence` where a sentence of the screen frames it. A raw read of its text said
// "[object Object]" for a command error of the desktop, Expo's English sentence in front of the
// phone's, and a code in the middle of a sentence. So the sources are read: each file says every
// error it shows through its reader, as many times as it has places that show one, and reads no
// error's text by hand. The readers themselves are pinned in `errors.test.ts` and
// `eventWriteError.test.ts`.

import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** An error's text read by hand: its message under any name or cast, the whole error as a
 *  string, its code spelled into a sentence. */
const RAW = [/\.message\b/, /\bString\((err|error|e)\)/, /\$\{err\.code\}/];

const READERS = {
  errorMessage: /(?<![A-Za-z])errorMessage\(err\)/g,
  writeErrorMessage: /writeErrorMessage\(err, t\)/g,
};

/** How often a file says an error through `reader`, and what in it reads one by hand. */
export function errorsSaidIn(
  folder: string,
  file: string,
  reader: keyof typeof READERS,
): { places: number; byHand: string[] } {
  const source = readFileSync(join(folder, file), 'utf8');
  return {
    places: source.match(READERS[reader])?.length ?? 0,
    byHand: RAW.flatMap((raw) => raw.exec(source)?.[0] ?? []),
  };
}
