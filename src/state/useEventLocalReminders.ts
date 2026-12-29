import { useEffect, useState } from 'react';

import type { Reminder } from '@aperio/shared';

import { listEventLocalReminders } from '../api/client';

/**
 * The reminders Aperio keeps for ONE event and tells no provider about
 * (migration 0043).
 *
 * A reminder normally rides on the event: Aperio writes it into the
 * appointment, the provider stores it, and every other client of that calendar
 * rings too. These do not — they fire here, travel to the user's other devices
 * through Aperio's own sync, and reach nobody else on a shared calendar. The
 * event dialog shows them beside the event's own reminders, each row saying
 * which kind it is.
 *
 * Reads the whole (small) set and picks this event's row, rather than asking
 * per event: the same shape `list_color_overrides` has, and the dialog opens
 * once per event anyway.
 */
export interface EventLocalRemindersBinding {
  /** This event's private reminders; empty when it has none. */
  reminders: Reminder[];
  /** Whether the list was read: until then, and where that failed, an empty one is no
   *  answer. */
  known: boolean;
}

/** The empty answer, as ONE array.
 *
 *  A fresh `[]` per read would be a new identity every time, and the event
 *  dialog derives its whole baseline from this list: a new identity there means
 *  a new baseline, which it re-applies, which renders again. Same content, same
 *  array. */
const NONE: Reminder[] = [];

/** Whether two lists say the same thing, so the hook can keep the array it
 *  already handed out rather than mint a new one. The lists are a handful of
 *  small values, so comparing them beats making the callers defend themselves
 *  against identity churn. */
function sameReminders(a: readonly Reminder[], b: readonly Reminder[]): boolean {
  return a.length === b.length && JSON.stringify(a) === JSON.stringify(b);
}

export function useEventLocalReminders(
  calendarId: string | null,
  eventId: string | null,
): EventLocalRemindersBinding {
  const [reminders, setReminders] = useState<Reminder[]>(NONE);
  const [known, setKnown] = useState(false);

  useEffect(() => {
    let cancelled = false;
    if (!calendarId || !eventId) {
      setReminders(NONE);
      setKnown(true);
      return;
    }
    setKnown(false);
    void listEventLocalReminders()
      .then((rows) => {
        if (cancelled) return;
        const row = rows.find(
          (r) => r.calendar_id === calendarId && r.event_id === eventId,
        );
        const next = row?.reminders ?? NONE;
        setReminders((prev) => (sameReminders(prev, next) ? prev : next));
        setKnown(true);
      })
      .catch(() => {
        // Backend unreachable: an empty list reads as "none of its own", and
        // the next open tries again. Never guessed into the event's rows.
        if (!cancelled) setReminders(NONE);
      });
    return () => {
      cancelled = true;
    };
  }, [calendarId, eventId]);

  return { reminders, known };
}
