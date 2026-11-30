/**
 * The question before saving a task with a time into a list that keeps whole
 * days only (Google Tasks, Exchange), or `null` where nothing is lost: the
 * server would drop the time without an error (Toni, 2026-11-30: "Uhrzeit der
 * Aufgabe"). `storable` is the list's own answer (`canSetTaskTime`); the slots
 * are the form's, a time counting only with its date, as the save sends it.
 */
export function taskTimeLossQuestion(input: {
  storable: boolean;
  listName: string;
  scheduledDate: string;
  scheduledTime: string;
  deadlineDate: string;
  deadlineTime: string;
}): { key: string; values: Record<string, string> } | null {
  if (input.storable) return null;
  const timed =
    (input.scheduledDate !== '' && input.scheduledTime !== '') ||
    (input.deadlineDate !== '' && input.deadlineTime !== '');
  return timed
    ? { key: 'dialogs.task.timeLoss.question', values: { list: input.listName } }
    : null;
}
