import { describe, expect, it } from 'vitest';

import type { CalendarEvent, Task } from '../api/types';
import {
  EVENT_DND_TYPE,
  readEventDrag,
  readTaskDrag,
  setEventDrag,
  setTaskDrag,
  TASK_DND_TYPE,
} from './dragged';

/** Minimal DataTransfer stand-in (jsdom doesn't supply one). */
function fakeDataTransfer(): DataTransfer {
  const store = new Map<string, string>();
  return {
    effectAllowed: '',
    setData(type: string, val: string) {
      store.set(type, val);
    },
    getData(type: string) {
      return store.get(type) ?? '';
    },
    get types() {
      return Array.from(store.keys());
    },
  } as unknown as DataTransfer;
}

describe('what is dragged', () => {
  it('round-trips a task drag', () => {
    const dt = fakeDataTransfer();
    setTaskDrag(dt, { id: 't1', list_id: 'L1', title: 'A' } as Task);

    // The type is visible on dragover, the body only on the drop.
    expect(dt.types).toContain(TASK_DND_TYPE);

    expect(readTaskDrag(dt)).toMatchObject({ id: 't1', list_id: 'L1', title: 'A' });
  });

  it('returns null for a missing/invalid task payload', () => {
    expect(readTaskDrag(fakeDataTransfer())).toBeNull();
  });

  it('round-trips an event drag', () => {
    const dt = fakeDataTransfer();
    const event = { id: 'e1', calendar_id: 'c1', title: 'X' } as CalendarEvent;
    setEventDrag(dt, event);

    expect(dt.types).toContain(EVENT_DND_TYPE);
    const back = readEventDrag(dt);
    expect(back?.id).toBe('e1');
    expect(back?.calendar_id).toBe('c1');
  });

  it('returns null for a missing event payload', () => {
    expect(readEventDrag(fakeDataTransfer())).toBeNull();
  });
});
