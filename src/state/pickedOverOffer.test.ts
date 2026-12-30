import { expect, it } from 'vitest';

import { pickedOverOffer } from '@aperio/shared';

// Decision 160.
it('counts a picker as chosen only when it was left off its default', () => {
  expect(pickedOverOffer(false, 'cal-work', 'cal-local')).toBe(false);
  // Arrowed through and back: moved, but not chosen.
  expect(pickedOverOffer(true, 'cal-local', 'cal-local')).toBe(false);
  expect(pickedOverOffer(true, 'cal-work', 'cal-local')).toBe(true);
  expect(pickedOverOffer(true, 'cal-work', null)).toBe(true);
});
