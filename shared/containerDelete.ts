/**
 * The question before deleting a container — a task list, a calendar, a
 * contact book — which takes everything in it along: the title, and the
 * message for a local container or one of an account (`external`, with
 * `{{account}}`), where the delete happens at the source for every device.
 * Only an account's task list is ever deleted from Aperio (where its adapter
 * declares `delete_lists`); an account's calendar or contact book is not
 * offered on either surface, so those have no `external` message.
 * Both surfaces ask it before anything is deleted (Toni, 2026-11-30:
 * "Kalender löschen fragt"; the desktop deleted calendars and contact books
 * without asking).
 */
export type DeletedContainer = 'tasks' | 'calendars' | 'contacts';

export function containerDeleteKeys(kind: DeletedContainer): {
  title: string;
  local: string;
  external: string | null;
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
        external: null,
      };
    case 'contacts':
      return {
        title: 'dialogs.confirm.deleteContactListTitle',
        local: 'dialogs.confirm.deleteContactListMessage',
        external: null,
      };
  }
}
