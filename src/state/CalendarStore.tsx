import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';

import { CalendarStoreContext } from './calendarStoreContext';
import { handOverVisibility } from './handOverVisibility';
import { useShown } from './visibility';

import { containerColor, keepLastUsed, labelsLookup } from '@aperio/shared';
import {
  listAccounts,
  listCalendars,
  listColorLabels,
  listContactLists,
  listTaskLists,
} from '../api/client';
import type {
  AccountRow,
  Calendar,
  ColorLabel,
  ContactListRow,
  ContainerColor,
  TaskList,
} from '../api/types';

/**
 * Resolve each container's bound color-label to its *live* hex, so the
 * whole app (sidebar, panels, views) sees a single derived `color`. When
 * a container is bound (`color_label`), its display color becomes the
 * label's current hex; recoloring the label re-derives here and every
 * consumer re-renders. Unbound containers keep their native color.
 *
 * Module-private (not a component) so it stays out of react-refresh's way.
 */
function withResolvedColors<
  T extends { color: ContainerColor | null; color_label: string | null },
>(containers: T[], byId: Map<string, ColorLabel>): T[] {
  return containers.map((c) => {
    const { hex, labelName } = containerColor(c, byId);
    if (labelName === null || hex === null) return c;
    return { ...c, color: { hex, source: 'custom' as const } };
  });
}

/**
 * Calendar and task-list store.
 *
 * One context holds the **set of containers** (calendars, task lists) and
 * which of them the user currently has visible. Individual data hooks
 * (`useCalendarView`, `useTasks`) live next door and consume the selection
 * from here.
 *
 * What is shown belongs to this device, and the host keeps it (`useShown`).
 */

export interface CalendarStoreState {
  calendars: Calendar[];
  selectedCalendarIds: ReadonlySet<string>;
  refreshCalendars: () => Promise<void>;

  taskLists: TaskList[];
  selectedTaskListIds: ReadonlySet<string>;
  refreshTaskLists: () => Promise<void>;

  /** Address books (DESIGN.md §10). Each list has its own
   *  selection toggle so users can exclude e.g. the big read-only
   *  Global Address List from the contacts panel listing without
   *  hiding their personal books. */
  contactLists: ContactListRow[];
  selectedContactListIds: ReadonlySet<string>;
  refreshContactLists: () => Promise<void>;

  colorLabels: ColorLabel[];
  refreshColorLabels: () => Promise<void>;

  /** Accounts, used by the sidebar's tree view to group containers
   *  by their owning source. Refreshed alongside containers; the
   *  AccountsDialog also calls `refreshAccounts` after add/delete. */
  accounts: AccountRow[];
  refreshAccounts: () => Promise<void>;

  /** "Any catalog still doing its initial load" — the aggregate of the
   *  three per-type flags below. Kept for general consumers. */
  loading: boolean;
  /** Per-container-type initial-load flags. Each data hook gates on the
   *  ONE catalog it actually needs (events → calendars, tasks → task
   *  lists, contacts → contact lists) so a slow catalog from one source
   *  never blocks an unrelated view's first paint. This is what stops the
   *  task list from waiting seconds on a slow calendar enumeration. */
  calendarsLoading: boolean;
  taskListsLoading: boolean;
  contactListsLoading: boolean;
}


export function CalendarStoreProvider({ children }: { children: ReactNode }) {
  const { i18n } = useTranslation();
  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [taskLists, setTaskLists] = useState<TaskList[]>([]);
  const [contactLists, setContactLists] = useState<ContactListRow[]>([]);
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  const [accounts, setAccounts] = useState<AccountRow[]>([]);
  // Per-source initial-load flags (see CalendarStoreState). Each flips
  // independently the moment its own catalog read returns, so a slow
  // provider on one container type can't gate another type's first paint.
  const [calendarsLoading, setCalendarsLoading] = useState(true);
  const [taskListsLoading, setTaskListsLoading] = useState(true);
  const [contactListsLoading, setContactListsLoading] = useState(true);
  useEffect(() => void handOverVisibility(), []);
  useEffect(keepLastUsed, []);
  const shownCalendars = useShown('calendars', calendars);
  const shownTaskLists = useShown('tasks', taskLists);
  const shownContactLists = useShown('contacts', contactLists);
  // Until it is known what is hidden, nothing is drawn: it would show for a moment.
  const isUnknown = !shownCalendars.known;
  const loading = isUnknown || calendarsLoading || taskListsLoading || contactListsLoading;

  const refreshCalendars = useCallback(async () => {
    setCalendars(await listCalendars(i18n.language));
  }, [i18n.language]);

  const refreshTaskLists = useCallback(async () => {
    setTaskLists(await listTaskLists());
  }, []);

  const refreshContactLists = useCallback(async () => {
    setContactLists(await listContactLists(i18n.language));
  }, [i18n.language]);

  const refreshColorLabels = useCallback(async () => {
    const labels = await listColorLabels();
    setColorLabels(labels);
  }, []);

  const refreshAccounts = useCallback(async () => {
    // The language goes with the request: each row carries the name of its own
    // adapter, resolved by the backend, and the sidebar labels its account
    // branches from it.
    const list = await listAccounts(i18n.language);
    setAccounts(list);
  }, [i18n.language]);

  // Initial load: pull every catalog in parallel and drop EACH type's
  // loading flag the moment its own read returns — not after the slowest
  // of all of them. That decoupling is the point: the backend serves each
  // catalog from its snapshot without blocking on the network (a cold
  // snapshot refreshes in the background), so a slow calendar source no
  // longer holds the task list (or contacts) hostage at startup. The store
  // doesn't auto-refresh on dialog close — container creation happens
  // through the Sidebar, which calls refresh* directly, and CacheSyncListener
  // re-runs these when a background catalog refresh lands.
  useEffect(() => {
    let cancelled = false;
    void refreshCalendars().finally(() => {
      if (!cancelled) setCalendarsLoading(false);
    });
    void refreshTaskLists().finally(() => {
      if (!cancelled) setTaskListsLoading(false);
    });
    void refreshContactLists().finally(() => {
      if (!cancelled) setContactListsLoading(false);
    });
    void refreshColorLabels();
    void refreshAccounts();
    return () => {
      cancelled = true;
    };
  }, [
    refreshCalendars,
    refreshTaskLists,
    refreshContactLists,
    refreshColorLabels,
    refreshAccounts,
  ]);

  // Containers carry a color-label BINDING (`color_label`); resolve it to
  // the label's live hex once, here, so every consumer sees the bound
  // color via the usual `container.color`. Recoloring a label re-derives.
  const labelsById = useMemo(() => labelsLookup(colorLabels), [colorLabels]);
  const resolvedCalendars = useMemo(
    () => withResolvedColors(calendars, labelsById),
    [calendars, labelsById],
  );
  const resolvedTaskLists = useMemo(
    () => withResolvedColors(taskLists, labelsById),
    [taskLists, labelsById],
  );
  const resolvedContactLists = useMemo(
    () => withResolvedColors(contactLists, labelsById),
    [contactLists, labelsById],
  );

  const value = useMemo<CalendarStoreState>(
    () => ({
      calendars: resolvedCalendars,
      selectedCalendarIds: shownCalendars.ids,
      refreshCalendars,
      taskLists: resolvedTaskLists,
      selectedTaskListIds: shownTaskLists.ids,
      refreshTaskLists,
      contactLists: resolvedContactLists,
      selectedContactListIds: shownContactLists.ids,
      refreshContactLists,
      colorLabels,
      refreshColorLabels,
      accounts,
      refreshAccounts,
      loading,
      calendarsLoading: isUnknown || calendarsLoading,
      taskListsLoading: isUnknown || taskListsLoading,
      contactListsLoading: isUnknown || contactListsLoading,
    }),
    [
      resolvedCalendars,
      shownCalendars.ids,
      refreshCalendars,
      resolvedTaskLists,
      shownTaskLists.ids,
      refreshTaskLists,
      resolvedContactLists,
      shownContactLists.ids,
      refreshContactLists,
      colorLabels,
      refreshColorLabels,
      accounts,
      refreshAccounts,
      loading,
      isUnknown,
      calendarsLoading,
      taskListsLoading,
      contactListsLoading,
    ],
  );

  return (
    <CalendarStoreContext.Provider value={value}>
      {children}
    </CalendarStoreContext.Provider>
  );
}
