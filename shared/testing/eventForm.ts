// The editor of an event as the host opens it (`open_event`), for tests of how it looks and
// behaves. What a field takes along, what is shown for it and what a save writes is the
// core's, which these tests ask: it is tested in `cal_core::event_form`.

import {
  holdForm,
  type EventForm,
  type EventFormGiven,
  type EventFormOn,
  type FormCalendar,
  type Message,
  type OpenForm,
} from '../index';

import type { CalendarEvent, EventRepeat } from '../types';
import { ALL_REMINDERS } from './capabilities';
import { anEvent } from './items';

/** Where the device is, wherever the tests run. */
export const BERLIN = 'Europe/Berlin';

const FREQUENCIES = ['daily', 'weekly', 'monthly', 'yearly'] as const;

/** One of your own that keeps everything. */
export function aCalendar(more: Partial<FormCalendar> = {}): FormCalendar {
  return {
    id: 'cal-1',
    name: 'Privat',
    account_id: 'local',
    read_only: false,
    is_on_device: false,
    is_offered: !more.read_only,
    supports_scheduling: false,
    always_notifies_attendees: false,
    invitations_reply_only: false,
    notifier_name: null,
    invites_by_file: false,
    time_zones: 'all',
    end_zone: true,
    occurrence_zone: true,
    clears_zone: true,
    organizer: null,
    stores_occurrence_exceptions: true,
    recurrence: {
      frequencies: [...FREQUENCIES],
      interval_frequencies: [...FREQUENCIES],
      weekly_byday: true,
      monthly_day_of_month: true,
      relative_monthly: true,
      relative_yearly: true,
      fifth_weekday: true,
      count: true,
      until: true,
      on_demand: true,
    },
    ends_by_date: false,
    reminder_capabilities: ALL_REMINDERS,
    supports_event_color: false,
    default_reminders: [],
    signature: null,
    invitation_way: null,
    ...more,
  };
}

/** How often it repeats: never, or as `more` says. */
export function aRepeat(more: Partial<EventRepeat> = {}): EventRepeat {
  return {
    rrule: null,
    frequency: null,
    interval: 1,
    passed: null,
    weekdays: [],
    day: { month: null, falls: { on: 'start' } },
    week_start: null,
    ends: 'never',
    count: 10,
    until: null,
    written_end: null,
    ...more,
  };
}

export const WEEKLY = aRepeat({
  rrule: 'FREQ=WEEKLY;BYDAY=MO',
  frequency: 'weekly',
  weekdays: ['monday'],
});

/** Monday, 23 November 2026, from nine to ten in Berlin. */
export function aMonday(more: Partial<CalendarEvent> = {}): CalendarEvent {
  return anEvent({
    title: 'Teamrunde',
    start: '2026-11-23T08:00:00Z',
    end: '2026-11-23T09:00:00Z',
    tzid: BERLIN,
    end_tzid: BERLIN,
    ...more,
  });
}

/** An event that is stored. `slot`: the place it has in `series`. */
export const stored = (
  shown: CalendarEvent,
  more: Partial<Extract<EventFormOn, { opens: 'stored' }>> = {},
): EventFormOn => ({
  opens: 'stored',
  shown,
  slot: null,
  series: null,
  is_scope_asked: false,
  knows_private: true,
  ...more,
});

/** The date and the time an instant has in Berlin. */
function fields(at: string) {
  const berlin = new Intl.DateTimeFormat('sv-SE', {
    timeZone: BERLIN,
    dateStyle: 'short',
    timeStyle: 'short',
  });
  const [date, time] = berlin.format(new Date(at)).split(' ');
  return { date, time, at, is_carried: false };
}

/** The form with what `event` says. */
export function aForm(
  event: CalendarEvent = aMonday(),
  more: Partial<EventForm> = {},
): EventForm {
  const untouched = { chosen: null, alone: false };
  return {
    title: event.title,
    calendar_id: event.calendar_id,
    location: event.location ?? '',
    description: event.description ?? '',
    all_day: event.all_day,
    times: {
      start: fields(event.start),
      end: fields(event.end),
      start_clock: { kind: 'device' },
      end_clock: { kind: 'device' },
    },
    repeat: aRepeat(),
    set: null,
    color_label: event.color_label ?? null,
    reminders: event.reminders.map((reminder) => ({ ...reminder, attach: true })),
    reminders_from: 'own',
    attendees: event.attendees,
    notify: false,
    way: null,
    signature: null,
    scope: 'series',
    zones: { start: untouched, end: untouched, ruleClock: null, tookDefault: null },
    answered: null,
    unanswered: null,
    becomes: null,
    taken_as: null,
    ...more,
  };
}

interface Opened {
  on?: EventFormOn;
  form?: Partial<EventForm>;
  calendars?: FormCalendar[];
  note?: string | null;
}

/** An open editor of `event`. `on`: what it was opened on, where that is not all of it. */
export function anEditor(event: CalendarEvent = aMonday(), opened: Opened = {}) {
  const { on = stored(event), form, calendars = [aCalendar()], note = null } = opened;
  const given: EventFormGiven = { on, calendars, device: BERLIN, today: '2026-11-20' };
  return { form: holdForm({ form: aForm(event, form), given, note }) };
}

/** One of something new. */
export const aNew = (form: Partial<EventForm> = {}, more: Omit<Opened, 'form' | 'on'> = {}) =>
  anEditor(aMonday({ title: '' }), { on: { opens: 'new' }, form, ...more });

/** What the host answers to the call that opens an editor. */
export function opensAs({ form }: { form: OpenForm }, note: Message | null = null) {
  const now = form.read();
  return { step: 'done', is: 'form', form: now.form, given: now.given, note } as const;
}
