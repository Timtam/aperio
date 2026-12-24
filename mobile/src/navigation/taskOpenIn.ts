import { goesBy, type Task } from '@aperio/shared';
import type { NavigationState, PartialState } from '@react-navigation/native';

/** A navigation state, whole or partial, as the container and its routes hold it. */
export type AnyNavigationState = NavigationState | PartialState<NavigationState> | undefined;

interface RouteLike {
  name: string;
  params?: object;
  state?: AnyNavigationState;
}

/** The task a screen has open, as its route names it: the editor, the
 *  planner, the move / copy screen. */
function taskOf(route: RouteLike): { taskId: string; listId: string } | null {
  const params = route.params as Record<string, unknown> | undefined;
  if (params == null) return null;
  const named =
    route.name === 'TaskEditor' ||
    route.name === 'PlanTask' ||
    (route.name === 'MoveCopy' && params.kind === 'task');
  if (!named) return null;
  const { taskId, listId } = params;
  return typeof taskId === 'string' && typeof listId === 'string' ? { taskId, listId } : null;
}

/**
 * Whether a screen in `state` has `task` open: in any tab's stack, at any
 * depth, under whatever lies on top of it.
 */
export function taskOpenIn(
  state: AnyNavigationState,
  task: Pick<Task, 'id' | 'list_id' | 'was'>,
): boolean {
  return (state?.routes ?? []).some((route: RouteLike) => {
    const open = taskOf(route);
    if (open != null && goesBy(task, open.taskId) && open.listId === task.list_id) return true;
    return taskOpenIn(route.state, task);
  });
}
