import { describe, expect, it } from 'vitest';

import { leavesItsSeries } from '@aperio/shared';

describe('a detached occurrence', () => {
  it('has left its series only once its place in it is gone', () => {
    expect(leavesItsSeries({})).toBe(true);
    // Nothing has reached the provider while the event itself waits.
    expect(leavesItsSeries({ pending: 'not_sent' })).toBe(false);
    for (const deletion of ['waits', 'refused', 'busy', 'failed'] as const) {
      const original_left_in = { container: 'work', deletion };
      expect(leavesItsSeries({ original_left_in }), deletion).toBe(false);
    }
  });
});
