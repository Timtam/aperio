import type { TFunction } from 'i18next';

import {
  isImportantPriority,
  normalPriority,
  type PriorityScale,
  type Task,
  type TaskChange,
  type TaskOffer,
  taskOffers,
  type TaskStatus,
} from '@aperio/shared';

import type { ActionsMenuContent, MenuAction } from '../components/ActionsMenu';
import type { RowActions } from './useEventActions';

const STATUSES: readonly TaskStatus[] = ['open', 'in_progress', 'completed', 'cancelled'];
const PRIORITIES = ['low', 'medium', 'high'] as const;

/** What a list does with its tasks. */
export interface TaskRowDoes {
  toggle: () => void;
  edit: () => void;
  plan: () => void;
  duplicate: () => void;
  moveCopy: () => void;
  remove: () => void;
  setStatus: (status: TaskStatus) => void;
  change: (change: TaskChange) => void;
  /** Only where the day the task itself stands on is known. */
  goToCurrent?: () => void;
}

/**
 * What the row of a task does, in the task list and in the calendar. What it offers comes
 * from the core (`cal_core::row_offers`); `openMenu` opens a menu over the list.
 */
export function taskRowActions(
  task: Task,
  {
    t,
    isOnlyToRead,
    priorityScale,
    openMenu,
    does,
  }: {
    t: TFunction;
    /** Its list takes no change. */
    isOnlyToRead: boolean;
    priorityScale: PriorityScale;
    openMenu: (menu: ActionsMenuContent) => void;
    does: TaskRowDoes;
  },
): RowActions {
  const offers = taskOffers(task, isOnlyToRead);
  const isImportant = isImportantPriority(task.priority);
  const words = (offer: TaskOffer): string | null => {
    switch (offer) {
      case 'toggle':
        return t(task.status === 'completed' ? 'mobile.reopen' : 'mobile.complete');
      case 'edit':
        return t('mobile.editTaskLabel');
      case 'go_to_current':
        return does.goToCurrent ? t('chipMenu.goToCurrentTask') : null;
      case 'plan':
        return t('mobile.plan');
      case 'duplicate':
        return t('mobile.duplicate');
      case 'status':
        return t('chipMenu.status');
      case 'priority':
        // Of two levels, the entry is the other one.
        if (priorityScale !== 'two') return t('chipMenu.priority');
        return t(isImportant ? 'mobile.markNotImportant' : 'mobile.markImportant');
      case 'bring_back':
        return t('chipMenu.bringToBacklog');
      case 'move':
        return t('mobile.moveCopy');
      case 'copy':
        // One screen moves and copies.
        return offers.includes('move') ? null : t('chipMenu.copyTo');
      case 'delete':
        return t('mobile.delete');
    }
  };
  const actions = offers.flatMap((name): MenuAction[] => {
    const label = words(name);
    return label === null ? [] : [{ name, label, destructive: name === 'delete' }];
  });
  const run = (name: string) => {
    switch (name as TaskOffer) {
      case 'toggle':
        return does.toggle();
      case 'go_to_current':
        return does.goToCurrent?.();
      case 'plan':
        return does.plan();
      case 'duplicate':
        return does.duplicate();
      case 'status':
        return openMenu({
          title: `${t('chipMenu.status')}: ${task.title}`,
          actions: STATUSES.map((status) => ({
            name: status,
            label: t(`chipMenu.statusValue.${status}`),
            isChosen: task.status === status,
          })),
          onAction: (status) => does.setStatus(status as TaskStatus),
        });
      case 'priority':
        if (priorityScale === 'two') {
          return does.change({ change: 'priority', to: isImportant ? normalPriority() : 'high' });
        }
        return openMenu({
          title: `${t('chipMenu.priority')}: ${task.title}`,
          actions: PRIORITIES.map((priority) => ({
            name: priority,
            label: t(`dialogs.task.priority.${priority}`),
            isChosen: task.priority === priority,
          })),
          onAction: (to) => does.change({ change: 'priority', to: to as Task['priority'] }),
        });
      case 'bring_back':
        return does.change({ change: 'bring_back' });
      case 'move':
      case 'copy':
        return does.moveCopy();
      case 'delete':
        return does.remove();
      default:
        return does.edit();
    }
  };
  return { actions, run };
}
