import { describe, expect, it } from 'vitest';

/**
 * Which task a phone screen has open (`mobile/src/navigation/taskOpenIn.ts`):
 * the silent day-start batch leaves such a task alone, as the desktop does
 * for one open in a dialog. The phone has no test runner of its own, so its
 * module runs here.
 */

/** Through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const PHONE_OPEN = '../../mobile/src/navigation/taskOpenIn';

interface Route {
  name: string;
  key?: string;
  params?: object;
  state?: { routes: Route[]; index?: number };
}
type OpenIn = (
  state: { routes: Route[] } | undefined,
  task: { id: string; list_id: string; was?: string },
) => boolean;

async function openIn(): Promise<OpenIn> {
  const phone = (await import(/* @vite-ignore */ PHONE_OPEN)) as { taskOpenIn: OpenIn };
  return phone.taskOpenIn;
}

const t1 = { id: 't1', list_id: 'l1' };

/** The tab navigator at the root, one stack per tab. */
function tabs(...stacks: Route[][]): { routes: Route[] } {
  return {
    routes: stacks.map((routes, i) => ({ name: `Tab${i}`, state: { routes, index: routes.length - 1 } })),
  };
}

describe('taskOpenIn', () => {
  it('finds the editor, the planner and the move screen, in any tab, under another screen', async () => {
    const open = await openIn();
    for (const screen of [
      { name: 'TaskEditor', params: { taskId: 't1', listId: 'l1' } },
      { name: 'PlanTask', params: { taskId: 't1', listId: 'l1' } },
      { name: 'MoveCopy', params: { kind: 'task', taskId: 't1', listId: 'l1' } },
    ]) {
      const state = tabs([{ name: 'Events' }], [{ name: 'Tasks' }, screen, { name: 'Lists' }]);
      expect(open(state, t1)).toBe(true);
    }
  });

  it('finds one opened under the name Aperio gave it, whatever its provider calls it', async () => {
    const open = await openIn();
    const params = { taskId: 'aperio-new-1', listId: 'l1' };
    const state = tabs([{ name: 'Tasks' }, { name: 'TaskEditor', params }]);
    expect(open(state, { ...t1, was: 'aperio-new-1' })).toBe(true);
  });

  it('not another task, the same id in another list, a new task, or an event', async () => {
    const open = await openIn();
    const state = tabs([
      { name: 'Tasks' },
      { name: 'TaskEditor', params: { taskId: 't2', listId: 'l1' } },
      { name: 'TaskEditor', params: { taskId: 't1', listId: 'l2' } },
      { name: 'TaskEditor', params: { taskId: null, listId: 'l1' } },
      { name: 'MoveCopy', params: { kind: 'event', event: { id: 't1' } } },
    ]);
    expect(open(state, t1)).toBe(false);
    expect(open(undefined, t1)).toBe(false);
  });
});
