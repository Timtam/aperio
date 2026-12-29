import { describe, expect, it } from 'vitest';
import { madeNoReminderChoice } from '@aperio/shared';

describe('"no reminder choice was made"', () => {
  it('is true only for an editor nobody touched that carries nothing', () => {
    // The rule both editors now ask instead of each spelling it out. It is the
    // only thing that lets a calendar's attached default reach the
    // appointment, and getting it wrong is silent on both platforms.
    expect(madeNoReminderChoice(false, [])).toBe(true);
  });

  it('is false once the user has touched the reminders', () => {
    // An emptied list is a decision — "no reminder" — and must not be refilled.
    expect(madeNoReminderChoice(true, [])).toBe(false);
  });

  it('is false when the appointment carries reminders of its own', () => {
    expect(madeNoReminderChoice(false, [{}])).toBe(false);
    expect(madeNoReminderChoice(true, [{}])).toBe(false);
  });
});
