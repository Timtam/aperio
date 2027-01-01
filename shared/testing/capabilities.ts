// What an adapter that says nothing takes, as `plugin_core::manifest` has it.

import type { RecurrenceCapabilities, ReminderCapabilities, TaskCapabilities } from '../index';

/** Mirrors `plugin_core::RecurrenceCapabilities::default()` — full RFC 5545. */
export const DEFAULT_RECURRENCE_CAPABILITIES: RecurrenceCapabilities = {
  frequencies: ['daily', 'weekly', 'monthly', 'yearly'],
  interval_frequencies: ['daily', 'weekly', 'monthly', 'yearly'],
  relative_monthly: true,
  relative_yearly: true,
  fifth_weekday: true,
  weekly_byday: true,
  monthly_day_of_month: true,
  count: true,
  until: true,
  deletions_in_steps: false,
  ends_by_date: false,
  takes_changed_occurrences: false,
  on_demand: true,
};

/** Mirrors `cal_core::ReminderCapabilities::default()`: what every calendar provider keeps. */
export const DEFAULT_REMINDER_CAPABILITIES: ReminderCapabilities = {
  before_start: true,
  at_start: true,
  after_start: false,
  before_end: false,
  fixed_time: false,
  email: false,
  app_start: false,
  sounds: false,
  only_one: false,
};

/** What Aperio's own store keeps. */
export const ALL_REMINDERS: ReminderCapabilities = {
  ...DEFAULT_REMINDER_CAPABILITIES,
  after_start: true,
  before_end: true,
  fixed_time: true,
  email: true,
  app_start: true,
  sounds: true,
};

/** Mirrors `plugin_core::TaskCapabilities::default()` — flat lists,
 *  single-level subtasks, cross-list move. */
export const DEFAULT_TASK_CAPABILITIES: TaskCapabilities = {
  nested_projects: false,
  subtasks: true,
  max_subtask_depth: null,
  sections: false,
  manageable_sections: false,
  deletes_tasks_with_section: false,
  task_recurrence: true,
  supports_in_progress: true,
  move_between_projects: true,
  reschedule_single_occurrence: true,
  task_time_of_day: true,
  one_task_date: false,
  task_span: false,
  create_lists: false,
  delete_lists: false,
  manageable: false,
  member_add_by: 'search',
  task_assignment: 'none',
  recurrence: DEFAULT_RECURRENCE_CAPABILITIES,
  reminders: { ...DEFAULT_REMINDER_CAPABILITIES, before_start: false, at_start: false },
};
