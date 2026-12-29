// What the row of an event or a task offers. The core says it, in the order of a menu
// (`cal_core::row_offers`); a frontend names each and does it.

import { coreRule } from './core';
import { isRecurringProjection } from './expandTaskOccurrences';
import type { EventOffer } from './generated/EventOffer';
import type { EventOffers } from './generated/EventOffers';
import type { TaskOffer } from './generated/TaskOffer';
import type { Task } from './types';

export type { EventOffer, EventOffers, TaskOffer };

/** What a task offers in a list that is only to read (`isOnlyToRead`), or not. */
export const taskOffers = (task: Task, isOnlyToRead: boolean): TaskOffer[] =>
  coreRule('task_offers', {
    is_subtask: task.parent_id != null,
    is_deferred: task.resurface_date != null,
    is_to_come: isRecurringProjection(task),
    is_only_to_read: isOnlyToRead,
  });
