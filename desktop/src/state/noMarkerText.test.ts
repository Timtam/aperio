import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

import {
  holdsMarker,
  literals,
  markersOf,
  markerTextIn,
} from '@aperio/shared/testing/markerText';

/** Nothing spells the facts of a core error as text (`shared/testing/markerText.ts`). */

const ROOT = join(__dirname, '..', '..', '..');
const SHARED = join(ROOT, 'shared');
const TOKENS = markersOf(SHARED);

/** A host's own words that only look like it, which a test hands over to show they stay
 *  words. Each must still be there, so none outlives its test. */
const LOOKALIKES = [
  'state/assigneePool.test.ts: "token-refused: x"',
  'state/eventWriteError.test.ts: "server-refused: x"',
];

describe('no marker text', () => {
  it('knows the words, and where a host would have put them', () => {
    expect(TOKENS).toContain('provider-busy');
    expect(TOKENS).toContain('partly-saved');
    expect(TOKENS).toContain('token-refused');
    expect(holdsMarker('partly-saved: x', TOKENS)).toBe(true);
    expect(holdsMarker('provider-busy http-429', TOKENS)).toBe(true);
    expect(holdsMarker('provider-busy', TOKENS)).toBe(false);
    expect(holdsMarker('forbidden: provider-busy: http-429', TOKENS)).toBe(true);
    expect(holdsMarker("has failed\n\u2192 Caused by: partly-saved: status", TOKENS)).toBe(true);
    expect(holdsMarker("has failed\n\u2192 Caused by: network: partly-saved x", TOKENS)).toBe(true);
    expect(holdsMarker(': provider-busy: http-429', TOKENS)).toBe(true);
    expect(holdsMarker('  partly-saved: x', TOKENS)).toBe(true);
    // Words that only quote one, as a refresh log's do, are words.
    expect(holdsMarker('access denied: provider-busy: http-429', TOKENS)).toBe(false);
  });

  it('reads every literal, in JSX and behind a regular expression too', () => {
    const snippet = [
      "const a = <div><Foo onChange={() => f()} />{'partly-saved: a'}</div>;",
      "const b = <p>Don't</p>; const c = 'provider-busy: c';",
      'const d = /"/.test(x) ? `token-refused: ${d}` : "";',
      "const e = new Error(`Calling the 'x' function has failed\\n\\u2192 Caused by: created-may-stand: e`);",
      "const f = { code: 'network', message: 'forbidden: server-refused: f' };",
      'const g = <p>uid-taken: g</p>;',
      'const h = { message: `${code}: provider-busy: h` };',
      "const i = ' section-full: i';",
    ].join('\n');
    const found = literals('snippet.tsx', snippet).filter((literal) => holdsMarker(literal, TOKENS));
    expect(found).toEqual([
      'partly-saved: a',
      'provider-busy: c',
      'token-refused: ',
      "Calling the 'x' function has failed\n\u2192 Caused by: created-may-stand: e",
      'forbidden: server-refused: f',
      'uid-taken: g',
      ': provider-busy: h',
      ' section-full: i',
    ]);
  });

  it('finds none in shared/ and src/ but the lookalikes it names', () => {
    expect(markerTextIn(SHARED, TOKENS)).toEqual([]);
    // This file's own literals show the rule.
    const found = markerTextIn(join(ROOT, 'src'), TOKENS).filter(
      (one) => !one.startsWith('state/noMarkerText.test.ts: '),
    );
    expect([...new Set(found)].sort()).toEqual(LOOKALIKES);
  });
});
