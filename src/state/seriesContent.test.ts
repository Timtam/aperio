import { describe, expect, it } from 'vitest';

import type { Reminder } from '../api/types';
import { seriesContent, type EventContent } from './seriesContent';

const before = (minutes: number): Reminder => ({
  kind: { type: 'relative', minutes_before: minutes },
  sound: null,
});

const SHOWN: EventContent = {
  title: 'Standup',
  description: null,
  location: 'Raum 1',
  reminders: [before(10), before(60)],
  attendees: ['anna@example.org', 'bob@example.org'],
};

describe('the whole series, saved from one of its occurrences', () => {
  it('keeps what somebody else changed where you changed nothing', () => {
    const now: EventContent = {
      title: 'Daily',
      description: 'Agenda',
      location: 'Raum 2',
      reminders: [before(5)],
      attendees: ['anna@example.org'],
    };
    // Read back by the form: blanks trimmed, the same rows in another order.
    const untouched: EventContent = {
      title: 'Standup ',
      description: '',
      location: ' Raum 1',
      reminders: [before(60), before(10)],
      attendees: ['Bob@example.org', 'anna@example.org'],
    };
    expect(seriesContent(untouched, SHOWN, now)).toEqual({ write: now, opened: now });
  });

  it.each<Partial<EventContent>>([
    { title: 'Retro' },
    { description: 'Neu' },
    { location: null },
    { reminders: [before(10)] },
    { attendees: [] },
  ])('writes what you changed, over what the form showed: %j', (edit) => {
    const now = { ...SHOWN, title: 'Daily', location: 'Raum 2' };
    const [field] = Object.keys(edit) as (keyof EventContent)[];
    expect(seriesContent({ ...SHOWN, ...edit }, SHOWN, now)).toEqual({
      write: { ...now, ...edit },
      opened: { ...now, [field]: SHOWN[field] },
    });
  });
});
