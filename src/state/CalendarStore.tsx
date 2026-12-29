import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';

import { CalendarStoreContext } from './calendarStoreContext';
import { handOverVisibility } from './handOverVisibility';
import { useShown } from './visibility';

import {
  containerColor,
  labelsLookup,
  sectionColorMap,
  sortSections,
} from '@aperio/shared';
import {
  getSections,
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
  Section,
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

/** A section write that landed, for the read after it
 *  (`loadSections`' `afterWrite`): the section as written, or the one
 *  removed. `local`: the write stayed on this device (a section's colour,
 *  even for an external list), so the read after it is no part of a write
 *  at the provider and waits like any other while the account is held. */
export interface SectionWrite {
  upsert?: Section;
  remove?: string;
  local?: boolean;
}

export interface CalendarStoreState {
  calendars: Calendar[];
  selectedCalendarIds: ReadonlySet<string>;
  refreshCalendars: () => Promise<void>;

  taskLists: TaskList[];
  selectedTaskListIds: ReadonlySet<string>;
  refreshTaskLists: () => Promise<void>;

  /** Cached sections per list id (Vikunja buckets / Todoist sections /
   *  local sections). Populated lazily by `needSections` — a view
   *  calls it for the lists it's showing. Section-less lists cache
   *  an empty array, so a present-but-empty entry means "fetched, none".*/
  sectionsByList: Record<string, Section[]>;
  /** Sections written to a list whose sections could not be read yet: the
   *  read after the write failed, and so did every read before it. Kept
   *  apart from `sectionsByList`, so its readers still see the list unread
   *  and ask again; the pickers that write sections show them. The next read
   *  that works replaces them. */
  sectionsWritten: Record<string, Section[]>;
  /** Why the sections of a list never read could not be read: the failure of
   *  its last read, for the section pickers to say (decision 273). The next
   *  read that works removes it. */
  sectionsReadFailure: Record<string, unknown>;
  /** Fetch (and cache) the sections of one list. Returns them so a
   *  caller can use the result without waiting for the state update.
   *  A read that fails never rejects: it returns what an earlier read
   *  found, and a list never read keeps the failure in
   *  `sectionsReadFailure`. After a section write that landed, `afterWrite`
   *  names it: a read that fails then shows what was written (decision
   *  277) — in `sectionsWritten` while the list was never read. After a
   *  write at the provider that read asks even while a wait it named holds
   *  the account; any other read serves what the host keeps then. A list
   *  whose adapter has no sections is not asked: it has none. */
  loadSections: (listId: string, afterWrite?: SectionWrite) => Promise<Section[]>;
  /** Have the sections of `listIds` read, for a view that shows them: those no
   *  read brought yet, and that are not on their way. It is another function
   *  once a list arrived, so an effect asks again for one that failed. */
  needSections: (listIds: readonly string[]) => void;
  /** Each section's resolved *live* color hex, keyed by section id — the
   *  middle level of the task-color chain (task → section → list). A
   *  section with no bound label is absent. Re-derives when sections or
   *  color labels change. */
  sectionColorById: Map<string, string>;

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
  const [sectionsByList, setSectionsByList] = useState<
    Record<string, Section[]>
  >({});
  const [sectionsWritten, setSectionsWritten] = useState<
    Record<string, Section[]>
  >({});
  const [sectionsReadFailure, setSectionsReadFailure] = useState<
    Record<string, unknown>
  >({});
  // Per-source initial-load flags (see CalendarStoreState). Each flips
  // independently the moment its own catalog read returns, so a slow
  // provider on one container type can't gate another type's first paint.
  const [calendarsLoading, setCalendarsLoading] = useState(true);
  const [taskListsLoading, setTaskListsLoading] = useState(true);
  const [contactListsLoading, setContactListsLoading] = useState(true);
  useEffect(() => void handOverVisibility(), []);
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

  const sectionsRef = useRef(sectionsByList);
  sectionsRef.current = sectionsByList;
  const taskListsRef = useRef(taskLists);
  taskListsRef.current = taskLists;
  const writtenRef = useRef(sectionsWritten);
  writtenRef.current = sectionsWritten;
  const loadSections = useCallback(async (listId: string, afterWrite?: SectionWrite) => {
    // Sorted HERE, once, rather than at each of the half-dozen places that
    // render `sectionsByList` — the task view, the backlog rail, the day and
    // month grids, the task editor, the section editor. A comparator repeated
    // per consumer is a comparator that ends up applied in five of six.
    let secs: Section[];
    try {
      const list = taskListsRef.current.find((l) => l.id === listId);
      if (list?.task_capabilities?.sections === false) {
        // Nothing to read: a held account would answer busy for it.
        secs = [];
      } else {
        const fresh = afterWrite !== undefined && !afterWrite.local;
        secs = sortSections(await getSections(listId, fresh));
      }
    } catch (err) {
      const known = sectionsRef.current[listId];
      // A list never read keeps why, for the pickers to say (273); its
      // readers still see it unread, and the next of them asks again.
      if (known === undefined) {
        setSectionsReadFailure((prev) => ({ ...prev, [listId]: err }));
      }
      if (!afterWrite) {
        // Its readers call this without waiting: what an earlier read found
        // stays, rather than a rejection nobody handles.
        console.warn('reading the sections failed', err);
        return known ?? writtenRef.current[listId] ?? [];
      }
      // The write landed; only the read after it failed — a busy provider,
      // say. That is no reason to say the write failed, nor to show the list
      // as it was (decision 277): what was written shows, and the next read
      // corrects it.
      console.warn('reading the sections after a write failed; showing what was written', err);
      const withWrite = (base: Section[]) => {
        const kept = base.filter(
          (s) => s.id !== afterWrite.upsert?.id && s.id !== afterWrite.remove,
        );
        return sortSections(afterWrite.upsert ? [...kept, afterWrite.upsert] : kept);
      };
      if (known === undefined) {
        // Never read: the written section alone would stand as the whole
        // list, and no reader would ask again, its guard seeing the list
        // read. So it is kept apart, for the picker that wrote it, and the
        // next read asks.
        const shown = withWrite(writtenRef.current[listId] ?? []);
        writtenRef.current = { ...writtenRef.current, [listId]: shown };
        setSectionsWritten((prev) => ({ ...prev, [listId]: shown }));
        return shown;
      }
      secs = withWrite(known);
    }
    setSectionsByList((prev) => ({ ...prev, [listId]: secs }));
    if (listId in writtenRef.current) {
      const { [listId]: _read, ...rest } = writtenRef.current;
      writtenRef.current = rest;
      setSectionsWritten(rest);
    }
    setSectionsReadFailure((prev) => {
      if (!(listId in prev)) return prev;
      const { [listId]: _read, ...rest } = prev;
      return rest;
    });
    return secs;
  }, []);

  // Every view asks again whenever a list arrives, and each read takes a turn at
  // its provider: asked twice, the next one waits for nothing.
  const sectionsOnTheWay = useRef(new Set<string>());
  const needSections = useCallback(
    (listIds: readonly string[]) => {
      for (const listId of listIds) {
        if (listId in sectionsByList || sectionsOnTheWay.current.has(listId)) continue;
        sectionsOnTheWay.current.add(listId);
        void loadSections(listId).finally(() => sectionsOnTheWay.current.delete(listId));
      }
    },
    [sectionsByList, loadSections],
  );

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

  // Section colors: each section's bound label resolved to its live hex.
  // Sections carry only a label binding (no native color), so we look the
  // label up directly. The middle step of the task-color chain.
  const sectionColorById = useMemo(
    () => sectionColorMap(Object.values(sectionsByList).flat(), labelsById),
    [sectionsByList, labelsById],
  );

  const value = useMemo<CalendarStoreState>(
    () => ({
      calendars: resolvedCalendars,
      selectedCalendarIds: shownCalendars.ids,
      refreshCalendars,
      taskLists: resolvedTaskLists,
      selectedTaskListIds: shownTaskLists.ids,
      refreshTaskLists,
      sectionsByList,
      sectionsWritten,
      sectionsReadFailure,
      loadSections,
      needSections,
      sectionColorById,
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
      sectionsByList,
      sectionsWritten,
      sectionsReadFailure,
      loadSections,
      needSections,
      sectionColorById,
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
