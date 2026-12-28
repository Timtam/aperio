// Which events mean the same appointment — the mobile twin of the desktop
// `group_events` / `ungroup_event` / `event_groups_for_events` commands.
//
// Nothing here reaches a provider: grouping two events changes neither of
// them, and ungrouping leaves both exactly as they were.

import {
  hostCall,
  type EventGroup,
  type EventRef,
  type NewGroupMember,
  type SuggestionDecline,
} from '@aperio/shared';

/** Declare that these events mean the same appointment.
 *
 *  Joins an existing group when exactly one of them is already in one — the
 *  natural "and this one too". Rejects with a conflict when two of them are in
 *  DIFFERENT groups, because merging two claims about what an appointment is
 *  cannot be inferred from a request that did not ask for it. */
export const groupEvents = async (
  members: NewGroupMember[],
): Promise<EventGroup> =>
  hostCall('group_events', { members });

/** Take one event out of its group.
 *
 *  `null` when that dissolved the group (fewer than two members left) or the
 *  event was not grouped at all. */
export const ungroupEvent = async (
  calendarId: string,
  eventId: string,
  /**
   * This is Aperio tidying up its own records, not the user taking something
   * out — so it leaves no "these are not the same appointment" behind.
   *
   * The series carry sets it: a copy it cannot split is taken out of the head
   * group and put straight back into the new one, and recording that as a
   * refusal would bind a pair nobody ruled on, on every device, for good.
   */
  bookkeeping = false,
): Promise<EventGroup | null> => {
  return hostCall('ungroup_event', { calendar_id: calendarId, event_id: eventId, bookkeeping });
};

/** Dissolve a whole group. The events themselves are untouched. */
export const dissolveEventGroup = (groupId: string): Promise<void> =>
  hostCall('dissolve_event_group', { group_id: groupId });

/** Every group any of these events belongs to — whole, including members
 *  outside the range asked about. */
export const eventGroupsForEvents = async (
  events: EventRef[],
): Promise<EventGroup[]> =>
  hostCall('event_groups_for_events', { events });

/** Record that two events are NOT the same appointment.
 *
 *  Silences the OFFER only — grouping them by hand still works and never
 *  consults this. */
export const declineGroupSuggestion = (
  first: EventRef,
  second: EventRef,
): Promise<void> =>
  hostCall('decline_group_suggestion', { first, second });

/** Every pair the user has said is not one appointment. */
export const groupSuggestionDeclines = async (): Promise<SuggestionDecline[]> =>
  hostCall('group_suggestion_declines');

