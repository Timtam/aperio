import { useCallback, useEffect, useState } from 'react';

import { type ShowCompletedMap, showCompletedStore } from '@aperio/shared';

import { getUserPref, setUserPref } from '../api/client';

const store = showCompletedStore(getUserPref, setUserPref);

export interface TaskListShowCompleted {
  /** True when the list wants completed tasks kept in calendar views. */
  shouldShow: (listId: string) => boolean;
  /** Flip the preference for one list and persist asynchronously. */
  toggle: (listId: string) => void;
}

/** Which task lists keep their completed tasks in the calendar (`showCompletedStore`):
 *  the sidebar's menu and the calendar views. `shouldShow` is another function after every
 *  change, so memos keyed on it run again. */
export function useTaskListShowCompleted(): TaskListShowCompleted {
  const [shown, setShown] = useState<ShowCompletedMap>(store.current);
  useEffect(() => store.subscribe(setShown), []);
  const shouldShow = useCallback((listId: string) => shown[listId] === true, [shown]);
  return { shouldShow, toggle: store.toggle };
}
