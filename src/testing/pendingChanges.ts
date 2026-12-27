// Fixtures of the pending changes, for the tests of their words and of the page
// that shows them.

import type {
  AttendeeStatus,
  BookedMeeting,
  CalendarEvent,
  Contact,
  PendingChange,
  PendingWhat,
  Task,
} from '@aperio/shared';

type EditOf<S extends PendingWhat['of']> = Extract<PendingWhat, { of: S }>;

export function aTask(over: Partial<Task> = {}): Task {
  return {
    id: 'task-1',
    list_id: 'list-1',
    title: 'Milch kaufen',
    description: null,
    status: 'open',
    priority: 'medium',
    effort: 'medium',
    scheduled_date: null,
    scheduled_time: null,
    scheduled_end_time: null,
    deadline_date: null,
    deadline_time: null,
    deadline_reminder_days: null,
    recurrence: null,
    resurface_date: null,
    series_id: null,
    parent_id: null,
    section_id: null,
    color_label: null,
    reminders: [],
    assignees: [],
    sound: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    completed_at: null,
    etag: null,
    ...over,
  };
}

export function aContact(over: Partial<Contact> = {}): Contact {
  return {
    id: 'contact-1',
    list_id: 'book-1',
    display_name: 'Ada Lovelace',
    given_name: null,
    family_name: null,
    name_prefix: null,
    name_suffix: null,
    organization: null,
    emails: [],
    phone_numbers: [],
    urls: [],
    birthday: null,
    anniversary: null,
    job_title: null,
    department: null,
    notes: null,
    members: null,
    has_photo: false,
    addresses: [],
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    etag: null,
    ...over,
  };
}

/** An hour on 24 December, on this device's clock. */
export function anEvent(over: Partial<CalendarEvent> = {}): CalendarEvent {
  return {
    id: 'event-1',
    calendar_id: 'cal-1',
    title: 'Zahnarzt',
    description: null,
    location: null,
    start: new Date(2026, 11, 24, 9, 30).toISOString(),
    end: new Date(2026, 11, 24, 10, 30).toISOString(),
    all_day: false,
    recurrence: null,
    tzid: null,
    end_tzid: null,
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    etag: null,
    ...over,
  };
}

/** An edit that names a place, as the list says it. */
export function anEventEdit(over: Partial<EditOf<'event'>> = {}): EditOf<'event'> {
  return {
    of: 'event',
    before: anEvent(),
    after: anEvent({ location: 'Praxis' }),
    fields: ['location'],
    theirs: null,
    their_fields: [],
    can_keep_mine: false,
    ...over,
  };
}

/** Your answer to its invitation, as the list says it. */
export function anAnswer(over: Partial<EditOf<'event'>> = {}): EditOf<'event'> {
  const says = (status: AttendeeStatus) =>
    anEvent({ attendee_responses: [{ email: 'ich@example.org', name: null, status }] });
  return anEventEdit({
    before: says('needs-action'),
    after: says('accepted'),
    fields: ['answer'],
    ...over,
  });
}

/** An edit that adds a note, as the list says it. */
export function aContactEdit(over: Partial<EditOf<'contact'>> = {}): EditOf<'contact'> {
  return {
    of: 'contact',
    before: aContact(),
    after: aContact({ notes: 'Turin' }),
    fields: ['notes'],
    theirs: null,
    their_fields: [],
    can_keep_mine: false,
    ...over,
  };
}

/** An edit from Medium to High, as the list says it. */
export function anEdit(over: Partial<EditOf<'task'>> = {}): EditOf<'task'> {
  return {
    of: 'task',
    before: aTask(),
    after: aTask({ priority: 'high' }),
    fields: ['priority'],
    theirs: null,
    their_fields: [],
    can_keep_mine: false,
    ...over,
  };
}

/** A meeting of which only the name is known. */
export const aMeeting = (over: Partial<BookedMeeting> = {}): BookedMeeting => ({
  id: 'meeting-1',
  title: 'Planung',
  start: null,
  end: null,
  repeat: null,
  apart: [],
  ...over,
});

/** The deletion of a meeting whose event is gone, as the list says it. */
export function aMeetingDeletion(over: Partial<EditOf<'meeting'>> = {}): EditOf<'meeting'> {
  return {
    of: 'meeting',
    before: aMeeting(),
    after: null,
    fields: [],
    theirs: null,
    their_fields: [],
    can_keep_mine: false,
    ...over,
  };
}

/** A meeting that takes over the new name of its event, as the list says it. */
export function aMeetingEdit(over: Partial<EditOf<'meeting'>> = {}): EditOf<'meeting'> {
  return aMeetingDeletion({
    after: aMeeting({ title: 'Planung Herbst' }),
    fields: ['title'],
    ...over,
  });
}

/** A waiting change of `google`, what its `kind` says. */
export function aChange(over: Partial<PendingChange> = {}): PendingChange {
  if (over.kind === 'edit_contact' || over.kind === 'delete_contact') {
    const { kind, ...rest } = over;
    const gone = kind === 'delete_contact' ? { after: null, fields: [] } : {};
    const of = { list_id: 'book-1', item_id: 'contact-1', title: 'Ada Lovelace' };
    return { ...aChange({ ...of, what: aContactEdit(gone), ...rest }), kind };
  }
  if (
    over.kind === 'create_event' ||
    over.kind === 'edit_event' ||
    over.kind === 'delete_event'
  ) {
    const { kind, ...rest } = over;
    const gone = kind === 'delete_event' ? { after: null, fields: [] } : {};
    const of = { list_id: 'cal-1', item_id: 'event-1', title: 'Zahnarzt' };
    return { ...aChange({ ...of, what: anEventEdit(gone), ...rest }), kind };
  }
  if (over.kind === 'answer_event') {
    const { kind, ...rest } = over;
    return { ...aChange({ kind: 'edit_event', what: anAnswer(), ...rest }), kind };
  }
  if (over.kind === 'edit_meeting' || over.kind === 'delete_meeting') {
    const { kind, ...rest } = over;
    const of = { list_id: 'google::meetings', item_id: 'meeting-1', title: 'Planung' };
    const what = kind === 'edit_meeting' ? aMeetingEdit() : aMeetingDeletion();
    return { ...aChange({ ...of, what, ...rest }), kind };
  }
  const edit = over.kind === 'delete_task' ? anEdit({ after: null, fields: [] }) : anEdit();
  return {
    id: 'change-1',
    account_id: 'google',
    account_name: null,
    list_id: 'list-1',
    item_id: 'task-1',
    kind: 'edit_task',
    of_a_move: false,
    of_split: false,
    old_series: null,
    origin: null,
    since: null,
    state: 'waiting',
    title: 'Milch kaufen',
    occurrence: null,
    what: edit,
    reason: null,
    unsure: false,
    in_part: false,
    taken_back: false,
    account_changed: false,
    mails: null,
    asks_for_mail: false,
    behind_another: false,
    hold: null,
    next_at_ms: null,
    created_at_ms: 0,
    changed_at_ms: 0,
    ...over,
  };
}
