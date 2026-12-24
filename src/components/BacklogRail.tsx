import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  assigneeSuffix,
  backlogWeeks,
  compareMachineStrings,
  effortSizeModifier,
  effortSuffix,
  isTaskDeferred,
  pendingSuffix,
  priorityMarker,
  priorityRank,
  prioritySuffix,
  splitDeadlinesByWeek,
  subtaskParentTitle,
  writeErrorMessage,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { Task } from '../api/types';
import { duplicateTaskAndSay } from './duplicateActions';
import { useDateFormat } from '../intl/dateFormat';
import { labelsLookup, resolveTaskColor } from '../intl/eventColor';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useBacklogLists } from '../state/useBacklogLists';
import { BacklogListsDialog } from './BacklogListsDialog';
import { useTaskCascadeEnabled } from '../state/taskCascadeContext';
import { useDialogState } from '../state/dialogStateContext';
import {
  moveTaskToBacklog,
  readTaskDrag,
  setTaskDrag,
  TASK_DND_TYPE,
} from '../state/moveActions';
import {
  BACKLOG_WIDTH_MAX,
  BACKLOG_WIDTH_MIN,
  useBacklogWidth,
} from '../state/useBacklogWidth';
import { useChipContextMenu } from '../state/useChipContextMenu';
import { useViewState } from '../state/viewStateContext';
import { useTaskDeleteRequest } from '../state/useTaskDeleteRequest';
import { useTasks } from '../state/useTasks';
import { withWaiting } from '../state/waitingWords';
import { useCurrentDayKey } from '../hooks/useCurrentDayKey';
import { backlogSectionNames } from '../intl/backlogSections';
import { PendingGlyph } from './PendingGlyph';

/** Parse a `YYYY-MM-DD` day key into a LOCAL Date (no UTC drift). */
function parseDayKey(key: string): Date {
  const [y, m, d] = key.split('-').map(Number);
  return new Date(y, m - 1, d);
}

/**
 * The rail's body is either the list or its "empty" line, and one takes the
 * other's place as tasks come and go: the Delete key's included, and a task
 * that arrives (by sync, say) while the empty line has the focus. The
 * part that leaves with the focus in it hands the focus to the part that
 * takes its place, so the focus never falls onto the page outside the app,
 * where a screen reader says nothing (review rounds 2 and 3 of #310).
 */
interface FocusHandoff {
  /** The leaving part had the focus. */
  leave(): void;
  /** Whether the arriving part takes the focus: the leaving part had it, and
   *  nothing else has taken it since. Answers once per leave. */
  take(): boolean;
}

function useFocusHandoff(): FocusHandoff {
  const left = useRef(false);
  return useMemo(
    () => ({
      leave: () => {
        left.current = true;
      },
      take: () => {
        if (!left.current) return false;
        left.current = false;
        const active = document.activeElement;
        return active == null || active === document.body;
      },
    }),
    [],
  );
}

/**
 * One part of the rail's body on the handoff: it says when it leaves with the
 * focus in it, or in a question of its own (`holdsFocus`: the question is a
 * portal and leaves with it), and takes the focus when it arrives in the
 * other's place. A layout cleanup runs while the part is still in the page,
 * so it can still tell where the focus is.
 */
function useFocusHandoffPart(
  handoff: FocusHandoff | undefined,
  ref: RefObject<HTMLElement | null>,
  holdsFocus?: () => boolean,
) {
  const holdsFocusRef = useRef(holdsFocus);
  useLayoutEffect(() => {
    holdsFocusRef.current = holdsFocus;
  });
  useLayoutEffect(() => {
    const node = ref.current;
    return () => {
      if (node?.contains(document.activeElement) || holdsFocusRef.current?.()) {
        handoff?.leave();
      }
    };
  }, [handoff, ref]);
  useEffect(() => {
    if (handoff?.take()) ref.current?.focus();
  }, [handoff, ref]);
}

/** The rail's body when no task is in it. Not a tab stop: it holds the focus
 *  only when the list hands it over. */
function BacklogEmpty({ focusHandoff }: { focusHandoff: FocusHandoff }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLParagraphElement>(null);
  useFocusHandoffPart(focusHandoff, ref);
  return (
    <p ref={ref} tabIndex={-1} className="backlog-rail__empty">
      {t('views.backlog.empty')}
    </p>
  );
}

/**
 * Backlog rail for the week / month planner — three sections, by horizon.
 *
 *   - **This week** (top): deadlines falling in the CALENDAR week that holds
 *     today, which is not "the next seven days" — it ends when the week ends,
 *     wherever the user's week-start setting puts that. Overdue deadlines land
 *     here too: the date sort puts them at the very top of the whole rail, and
 *     the tail is the last place the most urgent thing belongs.
 *   - **Next week**: the calendar week after that one, same rule.
 *   - **Other**: the deadlines beyond next week, still by date, and
 *     below them the classic priority backlog — open / in-progress, top-level
 *     tasks with no `scheduled_date` AND no deadline, not deferred, high → low.
 *
 * A deadline task appears regardless of the day plan, so one already scheduled
 * onto a day still shows here (it also keeps its grid due-marker) and a started
 * task is included — the rail is the one place to see what's due soonest.
 *
 * All three sections are drag sources (drop a chip on a day cell to schedule
 * it) and the rail is a drop target (drop a scheduled task back here to clear
 * its plan). The sections are the groups of ONE single-tab-stop `listbox`
 * (`BacklogList`: Arrow/Home/End/Page Up/Page Down move the active option via
 * `aria-activedescendant`, Enter opens, Shift+D plans, ContextMenu / Shift+F10
 * opens the task menu), so the rail stays fully keyboard/SR usable.
 *
 * Rendered as a fixed-width resizable column left of the grid; it joins the F6
 * region cycle, its list as the stop. Each chip carries its hierarchical color (task → section → list)
 * and a priority marker; deadline chips additionally show the due date.
 */
export function BacklogRail() {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const todayKey = useCurrentDayKey();
  const { tasks: allTasks } = useTasks();
  const { invalidateData } = useDialogState();
  const { colorLabels, sectionsByList, loadSections, taskLists, selectedTaskListIds } =
    useCalendarStore();
  // The backlog's OWN list filter, on top of the sidebar's. Hiding a list in
  // the sidebar removes it from the calendar days too, which is not what
  // somebody with a long household list wants — they want its dated tasks on
  // their days and its hundred undated ones out of the planning column.
  const { shows: showsInBacklog, hidden: hiddenLists } = useBacklogLists();
  const [listsOpen, setListsOpen] = useState(false);
  const tasks = useMemo(
    () => allTasks.filter((row) => showsInBacklog(row.list_id)),
    [allTasks, showsInBacklog],
  );
  // Only lists the sidebar shows: one switched off globally is not fetched at
  // all, so offering it here would promise something this filter cannot do.
  const offeredLists = useMemo(
    () => taskLists.filter((l) => selectedTaskListIds.has(l.id)),
    [taskLists, selectedTaskListIds],
  );
  const hiddenCount = offeredLists.filter((l) => hiddenLists.has(l.id)).length;
  // Two-level priority collapses low+medium into one band, so the rail's two
  // priority sorts have to ask which system is on (`priorityRank`, the
  // same door `cal_core::task_grouping::task_order` ranks with).
  const { priorityScale } = useTaskCascadeEnabled();
  const headingId = useId();
  const { width, setWidth } = useBacklogWidth();
  // Where a week begins is the user's setting, not a constant — the same one
  // the month grid lays its columns out by.
  const { weekStartsOn, weekNumbers } = useViewState();
  const rootRef = useRef<HTMLElement>(null);
  const focusHandoff = useFocusHandoff();

  // Drag the column's right edge to resize; the width persists and the grid
  // beside it flexes to fill the rest.
  const beginResize = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      e.preventDefault();
      const handle = e.currentTarget;
      const left = rootRef.current?.getBoundingClientRect().left ?? 0;
      handle.setPointerCapture(e.pointerId);
      const onMove = (ev: PointerEvent) => setWidth(ev.clientX - left);
      const onUp = () => {
        handle.releasePointerCapture(e.pointerId);
        handle.removeEventListener('pointermove', onMove);
        handle.removeEventListener('pointerup', onUp);
      };
      handle.addEventListener('pointermove', onMove);
      handle.addEventListener('pointerup', onUp);
    },
    [setWidth],
  );

  // Keyboard resize for the separator: Left/Right by a step, Home/End to the
  // bounds — keeps the splitter operable without a pointer.
  const onResizeKey = useCallback(
    (e: React.KeyboardEvent) => {
      const STEP = 16;
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setWidth(width - STEP);
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        setWidth(width + STEP);
      } else if (e.key === 'Home') {
        e.preventDefault();
        setWidth(BACKLOG_WIDTH_MIN);
      } else if (e.key === 'End') {
        e.preventDefault();
        setWidth(BACKLOG_WIDTH_MAX);
      }
    },
    [setWidth, width],
  );

  const ids = useMemo(() => new Set(tasks.map((row) => row.id)), [tasks]);
  // top-level (or orphaned) — subtasks travel with their parent.
  const isTopLevel = useCallback(
    (row: Task) => !row.parent_id || !ids.has(row.parent_id),
    [ids],
  );

  // Deadline section: ALL open / in-progress tasks with a deadline (scheduled or
  // not, started or not), earliest deadline first; priority then created-order
  // break ties within one date.
  const deadlineTasks = useMemo(
    () =>
      tasks
        .filter(
          // Include subtasks WITH their own deadline (each chip is labelled by
          // its parent); an undated subtask still travels with its parent and
          // stays out of the rail.
          (row) => row.status !== 'completed' && !!row.deadline_date,
        )
        .sort(
          (a, b) =>
            // Deadline day and creation instant are machine strings; only the
            // priority in between is a domain rule.
            compareMachineStrings(a.deadline_date ?? '', b.deadline_date ?? '') ||
            priorityRank(a.priority, priorityScale) -
              priorityRank(b.priority, priorityScale) ||
            compareMachineStrings(a.created_at, b.created_at),
        ),
    [tasks, priorityScale],
  );

  // The two calendar weeks the deadlines are split across. The user's own
  // week-start setting decides where a week begins — see `backlogWeeks`.
  const weeks = useMemo(
    () => backlogWeeks(todayKey, weekStartsOn),
    [todayKey, weekStartsOn],
  );
  const byWeek = useMemo(
    () => splitDeadlinesByWeek(deadlineTasks, weeks),
    [deadlineTasks, weeks],
  );

  // Priority backlog: the classic active backlog MINUS deadline tasks (those are
  // in the sections above), high → low priority.
  const priorityBacklog = useMemo(
    () =>
      tasks
        .filter(
          (row) =>
            row.status !== 'completed' &&
            !row.scheduled_date &&
            // deadline tasks are placed by their horizon — keep them out of
            // here so a task never appears in two sections.
            !row.deadline_date &&
            // a deferred backlog task (resurfaces on a future day) waits in the
            // task view's "Zukünftig" group, not the active rail.
            !isTaskDeferred(row, todayKey) &&
            isTopLevel(row),
        )
        .sort(
          (a, b) =>
            priorityRank(a.priority, priorityScale) -
            priorityRank(b.priority, priorityScale),
        ),
    [tasks, todayKey, isTopLevel, priorityScale],
  );

  // Everything else, as one list: the deadlines beyond next week first — still
  // by date, so the nearest is nearest the top — and the undated backlog below
  // them by priority. Two populations, one section, because that is what "the
  // rest" means to someone reading down the column.
  const everythingElse = useMemo(
    () => [...byWeek.later, ...priorityBacklog],
    [byWeek.later, priorityBacklog],
  );
  // Seen "Diese Woche (3) · KW 45", heard "Diese Woche, Kalenderwoche 45,
  // 3 Aufgaben" (calendar-week TODO, step 5).
  const sectionNames = backlogSectionNames(t, weeks, weekStartsOn, weekNumbers, {
    thisWeek: byWeek.thisWeek.length,
    nextWeek: byWeek.nextWeek.length,
    rest: everythingElse.length,
  });

  // Per-chip color follows the task → section → list chain. Sections load
  // lazily, so trigger a load for every list that has a rail task.
  const labelById = useMemo(() => labelsLookup(colorLabels), [colorLabels]);
  const listIds = useMemo(
    () =>
      Array.from(
        new Set(
          [...deadlineTasks, ...priorityBacklog].map((task) => task.list_id),
        ),
      ),
    [deadlineTasks, priorityBacklog],
  );
  useEffect(() => {
    for (const listId of listIds) {
      if (!(listId in sectionsByList)) void loadSections(listId);
    }
  }, [listIds, sectionsByList, loadSections]);

  const dropToBacklog = async (e: React.DragEvent) => {
    e.preventDefault();
    const payload = readTaskDrag(e.dataTransfer);
    if (!payload) return;
    const { task } = payload;
    if (!task.scheduled_date && !task.deadline_date) return; // already backlog
    try {
      const saved = await moveTaskToBacklog(task);
      invalidateData();
      const said = t('views.backlog.movedToBacklog', { title: task.title });
      announce(await withWaiting(said, [saved], t));
    } catch (err) {
      // A drop that failed may have landed in part — the date cleared, the
      // reopen turned away — so the views read again, as every other task
      // drop does (decision 277).
      invalidateData();
      announce(writeErrorMessage(err, t));
    }
  };

  const total = deadlineTasks.length + priorityBacklog.length;

  return (
    <section
      ref={rootRef}
      className="backlog-rail"
      data-region="backlog"
      aria-labelledby={headingId}
      style={{ flexBasis: `${width}px` }}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes(TASK_DND_TYPE)) return;
        // A task dragged over the rail → valid "back to backlog" drop.
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
      }}
      onDrop={(e) => void dropToBacklog(e)}
    >
      <div className="backlog-rail__bar">
        <h2 id={headingId} className="backlog-rail__heading">
          {t('views.backlog.heading', { count: total })}
        </h2>
        {/* On the column itself rather than in the sidebar: this is the one
            place the filter's effect is visible, and needing the sidebar open
            to steer it is the problem, not the solution. The count is in the
            NAME so a screen reader hears that something is filtered without
            having to open the dialog to find out. */}
        <button
          type="button"
          className="backlog-rail__lists"
          aria-label={
            hiddenCount > 0
              ? t('views.backlog.listsButtonFiltered', { count: hiddenCount })
              : t('views.backlog.listsButton')
          }
          onClick={() => setListsOpen(true)}
        >
          {t('views.backlog.listsButtonShort')}
        </button>
      </div>
      <BacklogListsDialog
        isOpen={listsOpen}
        onClose={() => setListsOpen(false)}
        taskLists={offeredLists}
      />
      <div className="backlog-rail__body">
        {total === 0 ? (
          <BacklogEmpty focusHandoff={focusHandoff} />
        ) : (
          <BacklogList
            labelledBy={headingId}
            sections={[
              {
                key: 'this-week',
                ...sectionNames.thisWeek,
                items: byWeek.thisWeek,
              },
              {
                key: 'next-week',
                ...sectionNames.nextWeek,
                items: byWeek.nextWeek,
              },
              {
                // The section mixes dated and undated rows; a chip without a
                // deadline simply renders none.
                key: 'rest',
                ...sectionNames.rest,
                items: everythingElse,
              },
            ]}
            labelById={labelById}
            todayKey={todayKey}
            focusHandoff={focusHandoff}
          />
        )}
      </div>
      {/* Drag (or arrow-key) the right edge to resize the column. */}
      <div
        className="backlog-rail__resizer"
        role="separator"
        aria-orientation="vertical"
        aria-label={t('views.backlog.resize')}
        aria-valuenow={width}
        aria-valuemin={BACKLOG_WIDTH_MIN}
        aria-valuemax={BACKLOG_WIDTH_MAX}
        tabIndex={0}
        onPointerDown={beginResize}
        onKeyDown={onResizeKey}
      />
    </section>
  );
}

interface BacklogSection {
  key: string;
  /** What the eye reads above the section. */
  heading: string;
  /** The section's name for the ear, when the heading does not read well
   *  aloud ("Diese Woche, Kalenderwoche 45, 3 Aufgaben"); the heading names
   *  the group when unset. */
  spoken?: string;
  items: Task[];
}

interface BacklogListProps {
  /** The rail's heading, which names the list. */
  labelledBy: string;
  /** This week, next week, the rest; an empty one is left out. */
  sections: BacklogSection[];
  labelById: ReturnType<typeof labelsLookup>;
  todayKey: string;
  /** Hands the focus to the rail's "empty" line when the list leaves with
   *  it, and takes it back when the list returns (`FocusHandoff`). */
  focusHandoff?: FocusHandoff;
}

/**
 * The rail's tasks as ONE `listbox` with a `group` per section (WAI-ARIA
 * "listbox with grouped options"; Toni, 2026-10-31). One tab stop, and one F6
 * stop: the arrows go through every task, across the sections, and a screen
 * reader names the section a move enters. Page Up / Page Down jump to the
 * section before or after.
 */
export function BacklogList({
  labelledBy,
  sections,
  labelById,
  todayKey,
  focusHandoff,
}: BacklogListProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const fmt = useDateFormat();
  const { tasks, taskListById } = useTasks();
  const { openTaskDialog, openPlanTask, invalidateData } = useDialogState();
  const { sectionColorById } = useCalendarStore();
  const { openForTask } = useChipContextMenu();
  const { requestTaskDelete, taskDeleteDialog, taskDeleteOpen } = useTaskDeleteRequest();
  const { visualEffortSizing, priorityScale } = useTaskCascadeEnabled();
  const [activeIndex, setActiveIndex] = useState(0);
  const groupId = useId();
  const listRef = useRef<HTMLDivElement>(null);
  // The Delete question is the list's own: a list that leaves while it is
  // open takes it along, and with it the focus (review round 3 of #310).
  useFocusHandoffPart(focusHandoff, listRef, () => taskDeleteOpen);

  const shown = sections.filter((section) => section.items.length > 0);
  const items = shown.flatMap((section) => section.items);
  // Where each shown section begins in `items`.
  const starts: number[] = [];
  let count = 0;
  for (const section of shown) {
    starts.push(count);
    count += section.items.length;
  }
  // Clamp the active option to the current list (it shrinks as tasks are
  // scheduled away). Derived, so it never points past the end.
  const activeIdx =
    items.length === 0 ? -1 : Math.min(activeIndex, items.length - 1);
  const optionId = (i: number) => `${groupId}-opt-${i}`;
  // The section `index` lies in.
  const sectionOf = (index: number) =>
    starts.reduce((found, start, i) => (index >= start ? i : found), 0);

  const onListKeyDown = (e: React.KeyboardEvent) => {
    if (activeIdx < 0) return;
    const task = items[activeIdx];
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        setActiveIndex(Math.min(activeIdx + 1, items.length - 1));
        return;
      case 'ArrowUp':
        e.preventDefault();
        setActiveIndex(Math.max(activeIdx - 1, 0));
        return;
      case 'Home':
        e.preventDefault();
        setActiveIndex(0);
        return;
      case 'End':
        e.preventDefault();
        setActiveIndex(items.length - 1);
        return;
      case 'PageDown': {
        // The first task of the next section; in the last, its last task.
        e.preventDefault();
        const next = sectionOf(activeIdx) + 1;
        setActiveIndex(next < starts.length ? starts[next] : items.length - 1);
        return;
      }
      case 'PageUp': {
        // The first task of this section; from there, of the one before.
        e.preventDefault();
        const here = sectionOf(activeIdx);
        setActiveIndex(
          activeIdx > starts[here] ? starts[here] : starts[Math.max(here - 1, 0)],
        );
        return;
      }
      case 'Enter':
      case ' ':
        e.preventDefault();
        openTaskDialog(task);
        return;
      case 'D':
      case 'd':
        if (e.shiftKey) {
          e.preventDefault();
          openPlanTask(task);
        } else if (e.ctrlKey || e.metaKey) {
          // Ctrl+D duplicates in place, matching TaskView.
          e.preventDefault();
          void duplicateTaskAndSay(task, { announce, invalidateData, t });
        }
        return;
      case 'Delete':
      case 'Backspace':
        // Asks and deletes, as in the tasks view (Toni, 2026-12-16).
        e.preventDefault();
        requestTaskDelete(task);
        return;
      case 'ContextMenu':
      case 'F10': {
        if (e.key === 'F10' && !e.shiftKey) return;
        e.preventDefault();
        const node = document.getElementById(optionId(activeIdx));
        const rect = node?.getBoundingClientRect();
        void openForTask(
          task,
          rect ? { x: rect.left, y: rect.bottom } : undefined,
        );
        return;
      }
      default:
        return;
    }
  };

  const chip = (task: Task, i: number) => {
    const children = tasks.filter((c) => c.parent_id === task.id);
    const listName = taskListById.get(task.list_id)?.name ?? task.list_id;
    const color = resolveTaskColor(
      task,
      taskListById,
      labelById,
      sectionColorById,
    );
    const priorityGlyph = priorityMarker(task.priority, priorityScale);
    const effortMod = visualEffortSizing
      ? effortSizeModifier(task.effort)
      : '';
    const parentTitle = subtaskParentTitle(task, tasks);
    const due = task.deadline_date
      ? fmt.format(parseDayKey(task.deadline_date), 'P')
      : null;
    const overdue = !!task.deadline_date && task.deadline_date < todayKey;
    const ariaLabel =
      due
        ? t('views.backlog.deadlineChipLabel', {
            title: task.title,
            list: listName,
            deadline: due,
            overdue: overdue ? t('views.backlog.overdueSuffix') : '',
            priority: prioritySuffix(t, task.priority, priorityScale),
            assignee: assigneeSuffix(t, task.assignees),
          })
        : t('views.backlog.chipLabel', {
            title: task.title,
            list: listName,
            priority: prioritySuffix(t, task.priority, priorityScale),
            assignee: assigneeSuffix(t, task.assignees),
          });
    return (
      <li
        key={task.id}
        id={optionId(i)}
        role="option"
        aria-selected={i === activeIdx}
        aria-label={
          ariaLabel +
          (parentTitle
            ? t('views.tasks.subtaskParent', { parent: parentTitle })
            : '') +
          effortSuffix(t, task.effort) +
          pendingSuffix(t, task)
        }
        className={
          'backlog-rail__chip' +
          (i === activeIdx ? ' backlog-rail__chip--active' : '') +
          (overdue ? ' backlog-rail__chip--overdue' : '') +
          (effortMod ? ` backlog-rail__chip--effort-${effortMod}` : '')
        }
        style={
          color.hex
            ? ({ '--event-color': color.hex } as React.CSSProperties)
            : undefined
        }
        draggable
        onDragStart={(e) => setTaskDrag(e.dataTransfer, task, children)}
        onClick={() => setActiveIndex(i)}
        onDoubleClick={() => {
          setActiveIndex(i);
          openTaskDialog(task);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          setActiveIndex(i);
          void openForTask(task, { x: e.clientX, y: e.clientY });
        }}
      >
        <span className="backlog-rail__chip-main">
          <span className="backlog-rail__chip-title">{task.title}</span>
          <PendingGlyph task={task} />
          {priorityGlyph && (
            <span
              className="backlog-rail__chip-priority"
              aria-hidden="true"
            >
              {priorityGlyph}
            </span>
          )}
        </span>
        {parentTitle && (
          <span className="backlog-rail__chip-parent" aria-hidden="true">
            ↳ {parentTitle}
          </span>
        )}
        {/* The list is NOT drawn here: the colour carries the belonging
            for a sighted reader, in a form that costs no line, and a
            screen reader has no colour to read so the list stays in the
            aria-label above.
            Worth knowing what the stripe actually resolves to
            (`resolveTaskColor`): the task's OWN colour label first, then
            its section's, and the list only as the fallback — and an
            overdue chip paints the stripe red regardless. So a task the
            user has coloured personally shows ITS colour here, not its
            list's. That is the point of setting a label, but it does
            mean the list is not always readable off the rail. */}
        {due && (
          <span className="backlog-rail__chip-meta">
            <span
              className={
                'backlog-rail__chip-deadline' +
                (overdue ? ' backlog-rail__chip-deadline--overdue' : '')
              }
              aria-hidden="true"
            >
              {due}
            </span>
          </span>
        )}
      </li>
    );
  };

  return (
    <>
      <div
        ref={listRef}
        className="backlog-rail__list"
        role="listbox"
        aria-labelledby={labelledBy}
        tabIndex={0}
        aria-activedescendant={activeIdx < 0 ? undefined : optionId(activeIdx)}
        data-region-target
        onKeyDown={onListKeyDown}
      >
        {shown.map((section, s) => (
          <ul
            key={section.key}
            role="group"
            aria-label={section.spoken}
            aria-labelledby={section.spoken ? undefined : `${groupId}-${section.key}`}
            className="backlog-rail__section"
          >
            <li
              role="presentation"
              id={`${groupId}-${section.key}`}
              className="backlog-rail__subheading"
            >
              {section.heading}
            </li>
            {section.items.map((task, j) => chip(task, starts[s] + j))}
          </ul>
        ))}
      </div>
      {taskDeleteDialog}
    </>
  );
}
