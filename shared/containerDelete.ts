/**
 * The question before deleting a container — a task list, a calendar, a
 * contact book — which takes everything in it along: the title, and the
 * message for a local container or one of an account (`external`, with
 * `{{account}}`), where the delete happens at the source for every device.
 * Both surfaces ask it before anything is deleted (Toni, 2026-11-30:
 * "Kalender löschen fragt"; the desktop deleted calendars and contact books
 * without asking).
 */
export type ContainerKind = 'tasks' | 'calendars' | 'contacts';

export function containerDeleteKeys(kind: ContainerKind): {
  title: string;
  local: string;
  external: string;
} {
  switch (kind) {
    case 'tasks':
      return {
        title: 'dialogs.confirm.deleteTaskListTitle',
        local: 'dialogs.confirm.deleteTaskListMessage',
        external: 'dialogs.confirm.deleteTaskListMessageExternal',
      };
    case 'calendars':
      return {
        title: 'dialogs.confirm.deleteCalendarTitle',
        local: 'dialogs.confirm.deleteCalendarMessage',
        external: 'dialogs.confirm.deleteCalendarMessageExternal',
      };
    case 'contacts':
      return {
        title: 'dialogs.confirm.deleteContactListTitle',
        local: 'dialogs.confirm.deleteContactListMessage',
        external: 'dialogs.confirm.deleteContactListMessageExternal',
      };
  }
}
