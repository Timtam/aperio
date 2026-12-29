import { describe, expect, it } from 'vitest';

import { eventGroupMemberKey, memberFromEvent } from '@aperio/shared';

describe('event groups', () => {
  it('keeps two members apart when a separator moves', () => {
    // Why the key is JSON and not a joined string: a provider id may contain
    // any character, so `("a b", "c")` and `("a", "b c")` must not collide. A
    // collision here claims a stranger belongs to a group.
    expect(eventGroupMemberKey('a b', 'c')).not.toBe(
      eventGroupMemberKey('a', 'b c'),
    );
  });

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
