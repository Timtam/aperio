// What is dragged, as its drop reads it.
//
// Items carry a JSON payload under a custom MIME type so a drop target in a
// different component (e.g. the sidebar) can resolve the dragged item
// without a shared store. The type is readable on `dragover` (via
// `dataTransfer.types`) to decide whether a row accepts the drop; the
// JSON body is only readable on `drop`.

import type { CalendarEvent, Task } from '../api/types';

export const TASK_DND_TYPE = 'application/aperio-task';
export const EVENT_DND_TYPE = 'application/aperio-event';

export function setTaskDrag(dt: DataTransfer, task: Task): void {
  dt.setData(TASK_DND_TYPE, JSON.stringify(task));
  dt.effectAllowed = 'move';
}

export function readTaskDrag(dt: DataTransfer): Task | null {
  const raw = dt.getData(TASK_DND_TYPE);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as Task;
  } catch {
    return null;
  }
}

export function setEventDrag(dt: DataTransfer, event: CalendarEvent): void {
  dt.setData(EVENT_DND_TYPE, JSON.stringify(event));
  dt.effectAllowed = 'move';
}

export function readEventDrag(dt: DataTransfer): CalendarEvent | null {
  const raw = dt.getData(EVENT_DND_TYPE);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as CalendarEvent;
  } catch {
    return null;
  }
}
