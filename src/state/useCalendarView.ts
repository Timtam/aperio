import { useEffect, useMemo, useState } from 'react';

import {
  calendarView,
  coreDoor,
  EMPTY_VIEW,
  localTimeZone,
  type CalendarView,
} from '@aperio/shared';

import { calendarWindow } from '../api/client';
import { useCalendarStore } from './calendarStoreContext';
import { useDialogState } from './dialogStateContext';
import { useStoredSettings } from './useSettings';
import { useViewState } from './viewStateContext';

/**
 * What the shown calendars hold between two moments, day by day, and with
 * `tasks` the shown task lists too. The core lays it out
 * (`cal_core::calendar_window`); the host reads what it has stored, so no
 * answer waits for a provider.
 *
 * Every view mounts this hook anew, and switching between them must not blank:
 * the last answer of each question is kept and shown at once, while the
 * question is asked again behind it. `dataVersion` counts up when something may
 * have changed and asks again too, with the old answer on screen until the new
 * one is there. The same days of the same calendars also stay on screen while
 * they are read with other task lists: without the appointments, the entry you
 * are on would be gone. Any other question whose answer is not known yet shows
 * nothing and says it is loading, never the days of another.
 */
const answers = new Map<string, Answer>();

interface Answer {
  view: CalendarView;
  /** The `dataVersion` it was read under. */
  version: number;
}

interface Shown {
  /** The question this answers. */
  key: string;
  /** The calendars and the days it is of. */
  of: string;
  view: CalendarView;
  loading: boolean;
}

function known(key: string, of: string, version: number, onScreen?: Shown): Shown {
  if (onScreen?.of === of && !onScreen.loading) return { ...onScreen, key };
  const answer = answers.get(key);
  if (answer === undefined) return { key, of, view: EMPTY_VIEW, loading: true };
  // Two that look alike may have been answered for since, on another of their days: that
  // question must not come again.
  const isLast = answer.version === version;
  const view = isLast ? answer.view : { ...answer.view, lookAlikes: EMPTY_VIEW.lookAlikes };
  return { key, of, view, loading: false };
}

/** Each test starts without answers. */
export function __resetCalendarViewsForTests(): void {
  answers.clear();
}

export function useCalendarView(
  range: { start: Date; end: Date },
  { tasks: withTasks = false }: { tasks?: boolean } = {},
) {
  const {
    selectedCalendarIds,
    calendars,
    calendarsLoading,
    selectedTaskListIds,
    taskLists,
    taskListsLoading,
  } = useCalendarStore();
  const { dataVersion } = useDialogState();
  const { focusedCalendarId } = useViewState();
  const { showCancelledEvents, finishedInCalendar, priorityScale } = useStoredSettings();

  const start = range.start.toISOString();
  const end = range.end.toISOString();
  // Focus mode shows one calendar and leaves the selection as it is.
  const ids = useMemo(
    () => (focusedCalendarId ? [focusedCalendarId] : [...selectedCalendarIds].sort()),
    [focusedCalendarId, selectedCalendarIds],
  );
  const listIds = useMemo(
    () => (withTasks ? [...selectedTaskListIds].sort() : []),
    [withTasks, selectedTaskListIds],
  );
  // The host reads what is set beside it: cancelled and finished ones are left out where
  // they are not to be shown, and tasks stand in the order of their priority. What was read
  // before that changed is not what it says now.
  const of = JSON.stringify([ids, start, end, showCancelledEvents, withTasks]);
  const key = JSON.stringify([of, withTasks && [listIds, finishedInCalendar, priorityScale]]);
  const isListing = calendarsLoading || (withTasks && taskListsLoading);

  // The state says which question it answers. A render that asks another reads
  // what is known of it here: the effect below runs after that render, which
  // would show the days of the question before.
  const [state, setState] = useState<Shown>(() => known(key, of, dataVersion));
  const shown = state.key === key ? state : known(key, of, dataVersion, state);

  useEffect(() => {
    // The rest of the store may take longer than the calendars do.
    if (isListing) return;
    let superseded = false;
    const settle = (view: CalendarView) => {
      answers.set(key, { view, version: dataVersion });
      setState({ key, of, view, loading: false });
    };
    if (ids.length === 0 && listIds.length === 0) {
      settle(EMPTY_VIEW);
      return;
    }
    calendarWindow({
      calendar_ids: ids,
      list_ids: listIds,
      start,
      end,
      device: localTimeZone(),
      language: coreDoor().languageTag(),
    }).then(
      (answer) => {
        if (!superseded) settle(calendarView(answer));
      },
      (err: unknown) => {
        if (superseded) return;
        console.warn('reading the calendars failed', err);
        setState((now) => ({ ...known(key, of, dataVersion, now), loading: false }));
      },
    );
    return () => {
      superseded = true;
    };
    // `key` says what `ids`, `listIds`, `start` and `end` hold.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isListing, key, dataVersion]);

  const calendarById = useMemo(
    () => new Map(calendars.map((calendar) => [calendar.id, calendar])),
    [calendars],
  );

  const taskListById = useMemo(
    () => new Map(taskLists.map((list) => [list.id, list])),
    [taskLists],
  );

  return { view: shown.view, loading: shown.loading, calendarById, taskListById };
}
