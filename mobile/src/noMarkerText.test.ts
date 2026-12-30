import { expect, it } from 'vitest';

import { markerTextIn } from '@aperio/shared/testing/markerText';

it('spells no fact of a core error as text (`shared/testing/markerText.ts`)', () => {
  expect(markerTextIn(__dirname)).toEqual([]);
});
