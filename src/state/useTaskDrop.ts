import { useCallback, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import type { FamilyTarget, Task } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useQuestions } from './useQuestions';
import { useTaskActions, useTellTask } from './useTaskActions';

/** The dropped tasks that are on their way, in the whole window: a task can be dropped on
 *  one row of the sidebar while it is on its way to another. */
const onTheirWay = new Map<string, OnItsWay>();

interface OnItsWay {
  to: FamilyTarget;
  /** The task as that leaves it. */
  arrived: Promise<Task>;
}

const isThere = (at: FamilyTarget, target: FamilyTarget) =>
  at.list_id === target.list_id &&
  // A drop on a list names no place inside it.
  (target.section_id == null || at.section_id === target.section_id);

/**
 * What a drop of a task on a list or a section does. The caller renders `questionDialog`
 * once.
 *
 * What is dragged is the task as its row had it. So a drop of one that is still on its way
 * waits until it is there and goes on from that; dropped on the same place once more there
 * is nothing left to do.
 */
export function useTaskDrop(): {
  drop: (task: Task, target: FamilyTarget) => void;
  questionDialog: ReactNode;
} {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { move } = useTaskActions();
  const tell = useTellTask();
  const { inTurn, questionDialog } = useQuestions();
  const drop = useCallback(
    (task: Task, target: FamilyTarget) => {
      // Two servers may each have a task 42.
      const key = JSON.stringify([task.list_id, task.id]);
      const before = onTheirWay.get(key);
      if (isThere(before?.to ?? task, target)) return;
      const run = async () => {
        let now = (await before?.arrived) ?? task;
        await inTurn(
          async (asker) => {
            if (isThere(now, target)) return;
            const told = await tell(move({ task: now, target }, asker));
            now = told?.task ?? now;
          },
          () => announce(t('actions.moveDropped', { title: task.title })),
        );
        return now;
      };
      const arrived = run().finally(() => {
        if (onTheirWay.get(key)?.arrived === arrived) onTheirWay.delete(key);
      });
      onTheirWay.set(key, { to: target, arrived });
    },
    [announce, inTurn, move, t, tell],
  );
  return { drop, questionDialog };
}
