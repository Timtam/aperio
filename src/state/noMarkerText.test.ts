import { join } from 'node:path';
import { expect, it } from 'vitest';

import { markersOf, markerTextIn } from '@aperio/shared/testing/markerText';

it('spells no fact of a core error as text (`shared/testing/markerText.ts`)', () => {
  const root = join(__dirname, '..', '..');
  const tokens = markersOf(join(root, 'shared'));
  expect(markerTextIn(join(root, 'src'), tokens)).toEqual([]);
});
