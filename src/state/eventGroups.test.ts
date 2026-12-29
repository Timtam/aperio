import { describe, expect, it } from 'vitest';

import { memberFromEvent } from '@aperio/shared';

describe('event groups', () => {
  it('takes the signature from the event as it is now', () => {
    expect(
      memberFromEvent({
        id: 'ev-a',
        calendar_id: 'work',
        title: 'Wochenplanung',
        start: '2026-08-10T08:00:00Z',
      }),
    ).toEqual({
      calendar_id: 'work',
      event_id: 'ev-a',
      title: 'Wochenplanung',
      starts_at: '2026-08-10T08:00:00Z',
    });
    // A titleless event still yields a usable member: the signature is a way
    // back to the event, not a requirement for joining.
    expect(
      memberFromEvent({ id: 'ev-a', calendar_id: 'work' }).title,
    ).toBe('');
  });
});
