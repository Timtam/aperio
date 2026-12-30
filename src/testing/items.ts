// A task, a contact and an event as a store hands them out, for the tests that need one.

import type { CalendarEvent, Contact, Task, TaskRecurrence } from '@aperio/shared';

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

/** Every day, week, … by the day a task is for, without an end. */
export const repeating = (frequency: TaskRecurrence['frequency']): TaskRecurrence => ({
  frequency,
  interval: 1,
  day_of_week: null,
  day_of_month: null,
  end: { type: 'never' },
  anchor: 'from_date',
  placement: 'schedule',
  fixed_dates: null,
});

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
