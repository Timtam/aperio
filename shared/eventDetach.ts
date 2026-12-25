// One occurrence of a series that becomes an event of its own, as both hosts take it.

import type { NewEvent } from './generated/NewEvent';
import type { Reminder } from './generated/Reminder';

/** `host_core::event_save::Detach`. */
export interface DetachOccurrence {
  /** The calendar of the series. */
  calendar_id: string;
  series: string;
  /** The slot it leaves. */
  occurrence: string;
  /** What it becomes, in the same calendar or in another one. With `may_wait` it comes
   *  back as it is shown until it stands there (`pending`), and its slot goes then. */
  event: NewEvent & { calendar_id: string; may_wait?: boolean };
  /** The reminders only Aperio has for it; without them, those the series has. */
  private_reminders?: Reminder[] | null;
}
