// The cal-core-native capability defaults, in one place.
//
// A task list whose adapter says nothing about a capability gets the value
// `TaskCapabilities::default()` / `RecurrenceCapabilities::default()` would
// have given it in Rust (`crates/plugin-core/src/manifest.rs`). Both frontends
// need them: the backend stamps every LISTED task list with the adapter's real
// capabilities, but a list that arrives from anywhere else — a command that
// answers with the bare `cal_core` row, a pre-capabilities snapshot — carries
// none, and the editors have to decide what to offer anyway.
//
// The SHAPES here are generated (see `shared/generated/`); only the default
// VALUES are restated, because ts-rs generates types, not `impl Default`. A
// field added in Rust therefore fails to compile here until its default is
// written down too.

import type { RecurrenceCapabilities, TaskCapabilities, TaskList } from './types';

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
};

/** What `list` can do. An absent block, as in a snapshot from before
 *  capabilities, reads as the default. */
export function capabilitiesOf(list: TaskList | undefined): TaskCapabilities {
  return { ...DEFAULT_TASK_CAPABILITIES, ...(list?.task_capabilities ?? {}) };
}

/** Can tasks in `list` be filed into a section (a Vikunja bucket, a Todoist
 *  section)? Not unless its adapter says so: a picker for what it cannot store
 *  would lose the choice on save. */
export function canAssignSection(list: TaskList | undefined): boolean {
  return capabilitiesOf(list).sections;
}

/**
 * Can a task in `list` carry a TIME OF DAY, or only a day?
 *
 * Google Tasks records only date information, and an Exchange task's dates
 * must be midnight. Both accepted the write and dropped the value, so the time
 * vanished on the next refresh with nothing anywhere to say why. The editor
 * asks first and leaves the control out where the answer is no.
 */
export function canSetTaskTime(list: TaskList | undefined): boolean {
  return capabilitiesOf(list).task_time_of_day ?? true;
}
