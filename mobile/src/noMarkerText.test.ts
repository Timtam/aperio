import { resolve } from 'node:path';
import { expect, it } from 'vitest';

import { markersOf, markerTextIn } from '@aperio/shared/testing/markerText';

it('spells nowhere the facts of a core error as text (`shared/testing/markerText.ts`)', () => {
  const tokens = markersOf(resolve(process.cwd(), '../shared'));
  expect(tokens).toContain('provider-busy');
  expect(markerTextIn(resolve(process.cwd(), 'src'), tokens)).toEqual([]);
});
