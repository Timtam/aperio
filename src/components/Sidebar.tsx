import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { ColorPickerModal } from './ColorPickerModal';
import { ConfirmDialog } from './ConfirmDialog';
import { PromptDialog } from './PromptDialog';
import { showContextMenu, type ContextMenuItemRequest } from '../api/client';
import type { CalendarEvent, ColorLabel, Task, TaskList } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { colourMenu, colourTaken, OTHER_COLOUR } from '../state/colourMenu';
import { useDialogState } from '../state/dialogStateContext';
import {
  EVENT_DND_TYPE,
  moveOrCopyEvent,
  prepareWrite,
  readEventDrag,
  readTaskDrag,
  TASK_DND_TYPE,
} from '../state/moveActions';
import {
  buildSidebarTree,
  flattenLeaves,
  LOCAL_ACCOUNT_ID,
  type AccountNode,
  type LeafNode,
  type SectionNode,
} from '../state/sidebarTree';
import { useContainerActions, useTellContainer } from '../state/useContainerActions';
import { useQuestions } from '../state/useQuestions';
import { useSetSetting, useSettings } from '../state/useSettings';
import { useSidebarExpansion } from '../state/useSidebarExpansion';
import { useTaskDrop } from '../state/useTaskDrop';
import { useViewState } from '../state/viewStateContext';
import { useShow } from '../state/visibility';
import { fetchAccountsNeedingConnect } from './accountsNeedingConnect';
import { useRefreshFailures } from '../state/useRefreshFailures';
import {
  type AccountFailure,
  type ContainerAt,
  type ContainerOffer,
  containerOffers,
  eventMoveQuestion,
  eventWriteErrorMessage,
  eventWriteLeftover,
  intoCalendarFailureText,
  intoCalendarRefusalText,
  invitationMoveQuestion,
  isSeriesOccurrence,
  type NewContainer,
  originalKeptSentence,
  placesFor,
  say,
  type PreparedAnew,
  SeriesNotLoadedError,
  type HowMuchShown,
  shownInNotice,
  type SourceKind,
  withWaiting,
} from '@aperio/shared';

/** Dragging a list below another: the menu's "Move under …" for the mouse. */
interface ReparentDrag {
  /** The lists that can be moved at all. */
  movable: ReadonlySet<string>;
  begin: (id: string) => void;
  end: () => void;
  /** Whether the dragged list may drop onto `targetId` as its parent. */
  canDropOn: (targetId: string) => boolean;
  /** Put the dragged list below `targetId`. */
  drop: (targetId: string) => void;
}

/** What is being renamed in its row. */
type Editing = { kind: SourceKind | 'account'; id: string; name: string };

/**
 * Sidebar: tree view of accounts → sections (Calendars / Tasks) →
 * individual containers, with multi-select via space and a single
 * tab stop on the container (`aria-activedescendant`).
 *
 * Keyboard model (W3C ARIA APG, treeview multi-select variant):
 *
 *   - ↑/↓     move focus between visible items (skipping collapsed
 *             children)
 *   - ←       on an open parent: collapse; on a leaf or closed parent:
 *             move to parent
 *   - →       on a closed parent: expand; on an open parent: focus
 *             first child
 *   - Home    first visible item
 *   - End     last visible item
 *   - Space   toggle selection on the focused item. For a parent
 *             with a `mixed` or `checked` state this clears every
 *             descendant; for `unchecked` it selects every descendant.
 *   - Enter   alias for Space
 *   - a-z     type-ahead: focus the next visible item whose name
 *             starts with the typed letter
 *
 * The flat list of visible items is recomputed on every render from
 * the tree + expansion state. That's O(n) over a handful of dozen
 * items and saves the alternative book-keeping (DOM walks, refs to
 * every item) which would be brittler with React's render model.
 *
 * Rename, delete, and create are kept as inline actions on the leaf
 * rows — the structural change is purely in the tree wrapping.
 */
export function Sidebar({
  collapsed,
}: {
  /** When true the sidebar is hidden (width 0) and taken out of the tab
   *  order / a11y tree via `inert`. The show/hide toggle lives in the slim
   *  rail to the left of the sidebar (App shell), not inside it — so it
   *  stays focusable while the sidebar is collapsed. */
  collapsed: boolean;
}) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  // Which accounts cannot be read, so that what stands under them may be old.
  const failures = useRefreshFailures();
  const {
    accounts,
    calendars,
    selectedCalendarIds,
    taskLists,
    selectedTaskListIds,
    contactLists,
    selectedContactListIds,
    colorLabels,
  } = useCalendarStore();
  const { openSettings, openTaskMembers, openSectionDialog } =
    useDialogState();
  // Accounts this device holds no credentials for. A failing refresh is the
  // SYMPTOM; a missing credential is the cause, and "updating is failing"
  // sends the user to look at their network when the answer is one sign-in.
  // Read from the same list the reconnect wizard uses, so the two can never
  // disagree about which accounts are affected, and re-read whenever the
  // account list itself changes (a sign-in is exactly such a change).
  const [needsConnect, setNeedsConnect] = useState<Set<string>>(new Set());
  useEffect(() => {
    let cancelled = false;
    void fetchAccountsNeedingConnect(i18n.language).then((pending) => {
      if (cancelled) return;
      setNeedsConnect(new Set((pending ?? []).map((a) => a.id)));
    });
    return () => {
      cancelled = true;
    };
  }, [accounts, i18n.language]);
  const expansion = useSidebarExpansion();
  const { finishedInCalendar } = useSettings();
  const setSetting = useSetSetting();
  const { focusedCalendarId, enterFocus, exitFocus } = useViewState();
  const isFocused = focusedCalendarId !== null;

  const tree = useMemo(
    () =>
      buildSidebarTree({
        accounts,
        calendars,
        taskLists,
        contactLists,
        selectedCalendarIds,
        selectedTaskListIds,
        selectedContactListIds,
      }),
    [
      accounts,
      calendars,
      taskLists,
      contactLists,
      selectedCalendarIds,
      selectedTaskListIds,
      selectedContactListIds,
    ],
  );

  // Flatten the tree to the list the user can navigate through. Each
  // entry carries enough context to render itself and to handle a
  // toggle/expand/collapse action without re-walking the tree. Hidden
  // children (those of a collapsed parent) are omitted entirely.
  const visible = useMemo<VisibleItem[]>(
    () => flattenTree(tree, expansion.isExpanded),
    [tree, expansion],
  );

  // ── Active descendant + keyboard navigation ───────────────────────
  const treeId = useId();
  const itemId = useCallback(
    (key: string) => `${treeId}-node-${key}`,
    [treeId],
  );

  const [focusedKey, setFocusedKey] = useState<string | null>(null);

  // Once the tree first populates, focus the first item so arrow-key
  // navigation has a starting point. Don't override an existing
  // focused key (the user may have already moved around).
  useEffect(() => {
    if (focusedKey === null && visible.length > 0) {
      setFocusedKey(visible[0].key);
    }
    // If the focused row disappears (account deleted, section
    // collapsed), fall back to the closest survivor.
    if (focusedKey !== null && !visible.some((v) => v.key === focusedKey)) {
      setFocusedKey(visible[0]?.key ?? null);
    }
  }, [visible, focusedKey]);

  // ── Inline rename plumbing ────────────────────────────────────────
  // Identifies the leaf currently in edit mode (`null` = no edit).
  const [editing, setEditing] = useState<Editing | null>(null);
  const [draft, setDraft] = useState('');
  // Set after commit/cancel — kicks the next `useEffect` into
  // returning DOM focus to the tree container so the aria-active
  // descendant takes over from the unmounted input. Boolean rather
  // than the edit target itself: the tree owns the tab stop, all we
  // need is "should focus go back to the tree?".
  const [restoreFocusToTree, setRestoreFocusToTree] = useState(false);

  // Set when the user picks "Other color…" on a container — drives the
  // custom-color modal. `initialHex` seeds the composer with the
  // container's currently-resolved color.
  const [customColorFor, setCustomColorFor] = useState<
    (ContainerAt & { initialHex: string | null }) | null
  >(null);

  const containers = useContainerActions();
  const tell = useTellContainer();
  const { begin, questionDialog } = useQuestions();

  const applyCustomColor = useCallback(
    async (label: ColorLabel) => {
      if (!customColorFor) return false;
      await tell(customColorFor.kind, containers.colour(customColorFor, label.id));
      return true;
    },
    [customColorFor, containers, tell],
  );

  // Ref on the `<div role="tree">` so we can move actual DOM focus
  // back to it after the rename input unmounts or the context menu
  // closes. Without this, `aria-activedescendant` stays accurate
  // but the user loses keyboard control of the tree entirely.
  const treeRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!restoreFocusToTree) return;
    treeRef.current?.focus({ preventScroll: true });
    setRestoreFocusToTree(false);
  }, [restoreFocusToTree]);

  const startEdit = useCallback(
    (row: Editing) => {
      setEditing(row);
      setDraft(row.name);
    },
    [],
  );

  const cancelEdit = useCallback(
    (restoreFocus: boolean) => {
      if (!editing) return;
      setEditing(null);
      setDraft('');
      if (restoreFocus) setRestoreFocusToTree(true);
    },
    [editing],
  );

  // Its provider may take a while. The field stands meanwhile, or was closed, and another
  // is open.
  const committing = useRef<Editing | null>(null);
  const openEdit = useRef(editing);
  useLayoutEffect(() => {
    openEdit.current = editing;
  }, [editing]);
  const commitEdit = useCallback(
    async (byHand: boolean) => {
      if (!editing || committing.current === editing) return;
      const { kind, id, name } = editing;
      committing.current = editing;
      const told = await (kind === 'account'
        ? tell('accounts', containers.renameAccount(id, draft))
        : tell(kind, containers.rename({ kind, id, name }, draft)));
      if (committing.current === editing) committing.current = null;
      if (openEdit.current !== editing) return;
      const isStillHere = treeRef.current?.contains(document.activeElement) ?? false;
      // The field stays open to try again.
      if (byHand && isStillHere && told?.stands === 'nothing') return;
      setEditing(null);
      setDraft('');
      if (byHand && isStillHere) setRestoreFocusToTree(true);
    },
    [editing, draft, containers, tell],
  );

  const onEditKey = useCallback(
    (e: KeyboardEvent<HTMLInputElement>) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        void commitEdit(true);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        cancelEdit(true);
      }
    },
    [commitEdit, cancelEdit],
  );

  // ── Create / delete actions ──────────────────────────────────────
  // A pending "name your new list" prompt. The three create buttons no
  // longer mint an auto-name and create immediately — they open this
  // prompt (pre-filled with the old auto-name as a suggestion), and the
  // actual create runs on submit with whatever the user typed. For task
  // lists the account is resolved first (when more than one is capable).
  const [createPrompt, setCreatePrompt] = useState<
    { kind: 'calendars' | 'contacts' } | { kind: 'tasks'; accountId: string } | null
  >(null);

  // Put a list below another, or on the top level where `below` is null: from the menu and
  // by dragging.
  const moveList = useCallback(
    (id: string, below: string | null) => {
      const list = taskLists.find((l) => l.id === id);
      if (list) void tell('tasks', containers.moveList(list, below));
    },
    [taskLists, containers, tell],
  );

  const [draggingListId, setDraggingListId] = useState<string | null>(null);
  const reparentDrag = useMemo<ReparentDrag>(() => {
    const places = draggingListId === null ? [] : placesFor(draggingListId, taskLists).below;
    const canMove = (list: TaskList) => containerOffers('tasks', list).includes('move');
    return {
      movable: new Set(taskLists.filter(canMove).map((l) => l.id)),
      begin: setDraggingListId,
      end: () => setDraggingListId(null),
      canDropOn: (targetId) => places.includes(targetId),
      drop: (targetId) => {
        setDraggingListId(null);
        if (draggingListId !== null) moveList(draggingListId, targetId);
      },
    };
  }, [draggingListId, taskLists, moveList]);

  // Where a new list can be created: Aperio itself, and the accounts that take one.
  const listAccounts = useMemo(
    () => accounts.filter((account) => account.takes_new_task_lists),
    [accounts],
  );

  const onCreateTaskList = useCallback(async () => {
    // One capable account (just local) → prompt straight away. Several →
    // a native picker (keyboard + mouse) for "which account?" first, then
    // the name prompt.
    if (listAccounts.length <= 1) {
      setCreatePrompt({ kind: 'tasks', accountId: LOCAL_ACCOUNT_ID });
      return;
    }
    const items: ContextMenuItemRequest[] = listAccounts.map((a) => ({
      id: `acct:${a.id}`,
      label: a.display_name,
    }));
    let selected: string | null = null;
    try {
      selected = await showContextMenu(items);
    } catch (err) {
      console.warn('show_context_menu failed', err);
    }
    if (selected?.startsWith('acct:')) {
      setCreatePrompt({ kind: 'tasks', accountId: selected.slice('acct:'.length) });
    }
  }, [listAccounts]);

  // Run the actual create once the user has named it in the prompt.
  const submitCreatePrompt = useCallback(
    (name: string, colour?: string | null) => {
      if (!createPrompt) return;
      const container: NewContainer =
        createPrompt.kind === 'tasks'
          ? { kind: 'tasks', name, account_id: createPrompt.accountId }
          : { kind: createPrompt.kind, name, colour };
      void tell(createPrompt.kind, containers.create(container));
    },
    [createPrompt, containers, tell],
  );

  // ── Context menu plumbing ────────────────────────────────────────
  //
  // Pops the OS-native context menu via Tauri's `tauri::menu::Menu`
  // popup — real Win32 / NSMenu / GTK menus that the platform's a11y
  // layer already knows about. Two triggers: right-click on a leaf
  // (mouse position implied), and Shift+F10 / ContextMenu key on the
  // focused row (window-logical position passed explicitly).
  //
  // The native menu eats keyboard focus while open and returns it to
  // our window on close. We then bounce focus back to the tree
  // container so `aria-activedescendant` takes the lead again.
  const openContextMenuForLeaf = useCallback(
    async (leaf: LeafNode, position?: { x: number; y: number }) => {
      const { kind, containerId, name } = leaf;
      const at: ContainerAt = { kind, id: containerId, name };
      const list = taskLists.find((l) => l.id === containerId);
      const rows = { calendars, tasks: taskLists, contacts: contactLists }[kind];
      const row = rows.find((one) => one.id === containerId);
      const offers = row ? containerOffers(kind, row) : [];

      // `kind: 'submenu'` and `kind: 'check'` are required where they stand: without them
      // the request reads as plain text, its children or its check-mark are dropped, and
      // choosing it does nothing.
      const places = (): ContextMenuItemRequest[] => {
        const { top, below } = placesFor(containerId, taskLists);
        const items: ContextMenuItemRequest[] = taskLists
          .filter((l) => below.includes(l.id))
          .map((l) => ({ id: `move:${l.id}`, label: l.name }));
        if (top) items.unshift({ id: 'move:', label: t('sidebar.menu.moveToTopLevel') });
        if (items.length === 0) return [];
        return [{ kind: 'submenu', label: t('sidebar.menu.moveUnder'), items }];
      };
      const entries: Record<ContainerOffer, () => ContextMenuItemRequest[]> = {
        rename: () => [{ id: 'rename', label: t('sidebar.menu.rename') }],
        move: places,
        members: () => [{ id: 'members', label: t('sidebar.menu.members') }],
        // The section editor is otherwise reached only from the task editor's field.
        sections: () => [{ id: 'addSection', label: t('dialogs.task.section.addAction') }],
        colour: () => [colourMenu(t, colorLabels, row?.color_label)],
        delete: () => [{ id: 'delete', label: t('sidebar.menu.delete') }],
      };
      // What the view does with it stands behind its name.
      const view: ContextMenuItemRequest[] = [];
      if (kind === 'calendars') {
        view.push(
          focusedCalendarId === containerId
            ? { id: 'focus-exit', label: t('sidebar.menu.focusExit') }
            : { id: 'focus-open', label: t('sidebar.menu.focusOpen') },
        );
      } else if (kind === 'tasks') {
        view.push({
          kind: 'check',
          id: 'toggle-show-completed',
          label: t('sidebar.menu.showCompletedInCalendar'),
          checked: finishedInCalendar.includes(containerId),
        });
      }
      const items = offers.flatMap((offer) => entries[offer]());
      items.splice(offers[0] === 'rename' ? 1 : 0, 0, ...view);

      let selected: string | null = null;
      try {
        selected = await showContextMenu(items, position);
      } catch (err) {
        console.warn('show_context_menu failed', err);
      }

      // Whatever opens over the tree takes the focus and gives it back by itself. Sending
      // it back to the tree here would win against it, and leave the user in the tree with
      // a field or a dialog open that they cannot reach.
      if (selected === 'rename') {
        startEdit(at);
        return;
      }
      if (selected === 'members') {
        openTaskMembers(containerId, name, list?.task_capabilities);
        return;
      }
      if (selected === 'addSection') {
        openSectionDialog(containerId, null);
        return;
      }
      if (selected === OTHER_COLOUR) {
        setCustomColorFor({ ...at, initialHex: leaf.colorHex });
        return;
      }
      if (selected === 'delete') {
        // The question gives the focus back to where it was.
        treeRef.current?.focus({ preventScroll: true });
        const asker = begin();
        if (asker) await tell(kind, containers.remove(at, asker));
        return;
      }
      setRestoreFocusToTree(true);
      const label = colourTaken(selected);
      if (label !== undefined) {
        await tell(kind, containers.colour(at, label));
      } else if (selected?.startsWith('move:')) {
        moveList(containerId, selected.slice('move:'.length) || null);
      } else if (selected === 'focus-open') {
        enterFocus(containerId);
        announce(t('sidebar.focus.enteredAnnouncement', { name }));
      } else if (selected === 'focus-exit') {
        exitFocus();
        announce(t('sidebar.focus.exitedAnnouncement'));
      } else if (selected === 'toggle-show-completed') {
        const shown = !finishedInCalendar.includes(containerId);
        const done = shown
          ? 'sidebar.menu.showCompletedAnnouncement'
          : 'sidebar.menu.hideCompletedAnnouncement';
        const to = { listId: containerId, shown };
        setSetting({ set: 'finishedInCalendar', to }, t(done, { name }));
      }
    },
    [
      startEdit,
      openTaskMembers,
      openSectionDialog,
      begin,
      containers,
      tell,
      moveList,
      taskLists,
      calendars,
      contactLists,
      colorLabels,
      t,
      focusedCalendarId,
      enterFocus,
      exitFocus,
      announce,
      finishedInCalendar,
      setSetting,
    ],
  );

  // Helper: find the leaf for a given visible item key. The
  // keyboard-triggered menu uses this to know what to populate.
  const findLeafByKey = useCallback(
    (key: string): LeafNode | null => {
      for (const account of tree) {
        for (const section of account.children) {
          // Nested lists too: a list under another has the same menu.
          const found = flattenLeaves(section.children).find((leaf) => leaf.key === key);
          if (found) return found;
        }
      }
      return null;
    },
    [tree],
  );

  const findAccountByKey = useCallback(
    (key: string): AccountNode | null =>
      tree.find((account) => account.key === key) ?? null,
    [tree],
  );

  // Account rows get a minimal context menu — just "rename", which
  // opens the inline editor. Mirrors the leaf menu's rename branch:
  // no tree-focus restore here, so startEdit's autoFocus input wins
  // the focus race instead of the tree-restore effect.
  const openContextMenuForAccount = useCallback(
    async (account: AccountNode, position?: { x: number; y: number }) => {
      const items: ContextMenuItemRequest[] = [
        { id: 'rename', label: t('sidebar.menu.rename') },
      ];
      let selected: string | null = null;
      try {
        selected = await showContextMenu(items, position);
      } catch (err) {
        console.warn('show_context_menu failed', err);
      }
      if (selected === 'rename') {
        startEdit({ kind: 'account', id: account.accountId, name: account.displayName });
      }
    },
    [t, startEdit],
  );

  const show = useShow();
  const toggleLeaf = useCallback(
    ({ kind, containerId, selected }: LeafNode) => show(kind, [containerId], !selected),
    [show],
  );
  // A parent shows everything below it where nothing is shown yet, and hides
  // it all otherwise.
  const toggleBranch = useCallback(
    ({ shown, sections }: { shown: HowMuchShown; sections: SectionNode[] }) => {
      for (const { kind, children } of sections) {
        const ids = flattenLeaves(children).map((leaf) => leaf.containerId);
        show(kind, ids, shown === 'none');
      }
    },
    [show],
  );

  // ── Keyboard handler on the tree container ───────────────────────
  // Type-ahead buffer: collected single-character keypresses within
  // a 700ms window become a prefix search.
  const typeBuffer = useRef('');
  const typeTimer = useRef<number | null>(null);

  const focusByIndex = useCallback(
    (idx: number) => {
      if (idx < 0 || idx >= visible.length) return;
      setFocusedKey(visible[idx].key);
    },
    [visible],
  );

  const onTreeKey = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      // Only the tree's own keys: a dialog opened from a row (the question
      // before a dropped meeting moves) is portalled out of the tree, but
      // React still bubbles its keys here. Enter on its buttons must press
      // them, not toggle the focused row.
      if (!e.currentTarget.contains(e.target as Node)) return;
      if (focusedKey === null || visible.length === 0) return;
      const idx = visible.findIndex((v) => v.key === focusedKey);
      if (idx < 0) return;
      const item = visible[idx];

      switch (e.key) {
        case 'ArrowDown':
          e.preventDefault();
          focusByIndex(Math.min(idx + 1, visible.length - 1));
          return;
        case 'ArrowUp':
          e.preventDefault();
          focusByIndex(Math.max(idx - 1, 0));
          return;
        case 'Home':
          e.preventDefault();
          focusByIndex(0);
          return;
        case 'End':
          e.preventDefault();
          focusByIndex(visible.length - 1);
          return;
        case 'ArrowRight': {
          e.preventDefault();
          // Leaves are expandable too when they nest child projects.
          const expandable = item.kind !== 'leaf' || item.hasChildren;
          if (!expandable) return;
          if (expansion.isExpanded(item.key)) {
            // Already open → move to first child if any.
            const first = visible.find(
              (v, i) => i > idx && v.parentKey === item.key,
            );
            if (first) setFocusedKey(first.key);
          } else {
            expansion.setExpanded(item.key, true);
          }
          return;
        }
        case 'ArrowLeft': {
          e.preventDefault();
          const expandable = item.kind !== 'leaf' || item.hasChildren;
          if (expandable && expansion.isExpanded(item.key)) {
            expansion.setExpanded(item.key, false);
          } else if (item.parentKey) {
            setFocusedKey(item.parentKey);
          }
          return;
        }
        case ' ':
        case 'Spacebar':
        case 'Enter':
          e.preventDefault();
          toggleItem(item);
          return;
        case 'F10':
          // Shift+F10 is the keyboard-canonical context-menu trigger
          // on every desktop OS. Without Shift, F10 falls through (it
          // moves focus to the OS menu bar on Windows and we don't
          // want to swallow that).
          if (
            e.shiftKey &&
            (item.kind === 'leaf' || item.kind === 'account')
          ) {
            e.preventDefault();
            const target = e.currentTarget.querySelector(
              `#${CSS.escape(itemId(item.key))}`,
            );
            const rect =
              target instanceof HTMLElement
                ? target.getBoundingClientRect()
                : null;
            if (rect) {
              const pos = { x: rect.left + 8, y: rect.bottom };
              if (item.kind === 'leaf') {
                const leaf = findLeafByKey(item.key);
                if (leaf) void openContextMenuForLeaf(leaf, pos);
              } else {
                const account = findAccountByKey(item.key);
                if (account) void openContextMenuForAccount(account, pos);
              }
            }
            return;
          }
          break;
        case 'ContextMenu': {
          // The Menu / ContextMenu key on Windows keyboards. Some
          // setups also surface it as Shift+F10 above; covering both
          // here is cheap.
          if (item.kind !== 'leaf' && item.kind !== 'account') return;
          e.preventDefault();
          const target = e.currentTarget.querySelector(
            `#${CSS.escape(itemId(item.key))}`,
          );
          const rect =
            target instanceof HTMLElement
              ? target.getBoundingClientRect()
              : null;
          if (rect) {
            const pos = { x: rect.left + 8, y: rect.bottom };
            if (item.kind === 'leaf') {
              const leaf = findLeafByKey(item.key);
              if (leaf) void openContextMenuForLeaf(leaf, pos);
            } else {
              const account = findAccountByKey(item.key);
              if (account) void openContextMenuForAccount(account, pos);
            }
          }
          return;
        }
      }

      // Type-ahead: collect printable single chars (no modifiers
      // beyond shift), reset on 700ms idle, jump to the next item
      // whose name starts with the buffer.
      if (
        e.key.length === 1 &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        /\S/.test(e.key)
      ) {
        typeBuffer.current = (typeBuffer.current + e.key).toLowerCase();
        if (typeTimer.current !== null) {
          window.clearTimeout(typeTimer.current);
        }
        typeTimer.current = window.setTimeout(() => {
          typeBuffer.current = '';
          typeTimer.current = null;
        }, 700);
        // Search from the next item, wrapping around. This matches
        // the "press 'c' twice to skip past the first c-row" pattern
        // most file managers use.
        const buf = typeBuffer.current;
        const ring = [...visible.slice(idx + 1), ...visible.slice(0, idx + 1)];
        const hit = ring.find((v) =>
          v.label.toLowerCase().startsWith(buf),
        );
        if (hit) setFocusedKey(hit.key);
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [
      focusedKey,
      visible,
      expansion,
      focusByIndex,
      findLeafByKey,
      findAccountByKey,
      openContextMenuForLeaf,
      openContextMenuForAccount,
      itemId,
    ],
  );

  const toggleItem = useCallback(
    (item: VisibleItem) => {
      if (item.kind === 'leaf') {
        const found = findLeafByKey(item.key);
        if (found) toggleLeaf(found);
        return;
      }
      for (const account of tree) {
        if (account.key === item.key) {
          toggleBranch({ shown: account.shown, sections: account.children });
        }
        const section = account.children.find((part) => part.key === item.key);
        if (section) toggleBranch({ shown: section.shown, sections: [section] });
      }
    },
    [tree, findLeafByKey, toggleLeaf, toggleBranch],
  );

  const prompted = {
    calendars: {
      title: 'sidebar.newCalendar',
      name: 'sidebar.newCalendarName',
      there: calendars.length,
    },
    tasks: {
      title: 'sidebar.newTaskList',
      name: 'sidebar.newTaskListName',
      there: taskLists.length,
    },
    contacts: {
      title: 'sidebar.newContactList',
      name: 'sidebar.newContactListName',
      there: contactLists.length,
    },
  }[createPrompt?.kind ?? 'calendars'];

  // ── Render ───────────────────────────────────────────────────────
  return (
    <aside
      id="app-sidebar"
      className={'sidebar' + (collapsed ? ' sidebar--collapsed' : '')}
      aria-label={t('sidebar.label')}
      data-region="sidebar"
      // While collapsed the panel shrinks to width 0; `inert` takes its
      // (still-mounted) tree out of the tab order and a11y tree so Tab/F6
      // skip the hidden content. The toolbar toggle brings it back.
      {...(collapsed ? ({ inert: '' } as { inert: '' }) : {})}
    >
      <h2 className="sidebar__heading">{t('sidebar.containersHeading')}</h2>
      {/* SR-only hint that describes the tree's interaction model.
          Surfaces on focus so the user learns the context-menu
          trigger without it cluttering the visual UI. */}
      <p id={`${treeId}-hint`} className="sr-only">
        {t('sidebar.tree.contextMenuHint')}
      </p>
      {/* The tree itself owns the tab stop. aria-activedescendant
          tells assistive tech which row is "focused" inside the
          tree without React having to focus DOM nodes individually. */}
      <div
        ref={treeRef}
        role="tree"
        aria-label={t('sidebar.treeLabel')}
        aria-describedby={`${treeId}-hint`}
        aria-multiselectable="true"
        tabIndex={0}
        onKeyDown={onTreeKey}
        aria-activedescendant={
          focusedKey ? itemId(focusedKey) : undefined
        }
        onContextMenu={(e) => {
          // Walk up from the click target to find the originating
          // treeitem element; we keyed it with `itemId(...)`. If
          // the click missed every leaf (clicked the padding around
          // a row), fall through to the OS context menu — there's
          // nothing actionable here.
          const target = e.target as HTMLElement;
          const item = target.closest('[role="treeitem"]');
          if (!(item instanceof HTMLElement)) return;
          // Extract the visible-item key from the DOM id. The shape
          // is `${treeId}-node-${key}` so we just strip the prefix.
          const prefix = `${treeId}-node-`;
          if (!item.id.startsWith(prefix)) return;
          const key = item.id.slice(prefix.length);
          const leaf = findLeafByKey(key);
          if (leaf) {
            e.preventDefault();
            setFocusedKey(key);
            // Omit `position`: the OS anchors at the cursor by default,
            // which handles multi-monitor / RTL edge cases for us.
            void openContextMenuForLeaf(leaf);
            return;
          }
          // Account header rows also offer a (rename-only) menu.
          const account = findAccountByKey(key);
          if (!account) return; // not a leaf or account row — skip
          e.preventDefault();
          setFocusedKey(key);
          void openContextMenuForAccount(account);
        }}
        className={
          'sidebar__tree' +
          (isFocused ? ' sidebar__tree--in-focus-mode' : '')
        }
      >
        {tree.map((account) => (
          <AccountSubtree
            key={account.key}
            account={account}
            kindName={account.kindName}
            failure={failures.get(account.accountId)}
            needsConnect={needsConnect.has(account.accountId)}
            expansion={expansion}
            focusedKey={focusedKey}
            onFocusKey={setFocusedKey}
            itemId={itemId}
            editing={editing}
            draft={draft}
            onDraftChange={setDraft}
            onCancelEdit={cancelEdit}
            onCommitEdit={commitEdit}
            onEditKey={onEditKey}
            onToggleLeaf={toggleLeaf}
            onToggleSection={(section) =>
              toggleBranch({ shown: section.shown, sections: [section] })
            }
            onToggleAccount={(node) =>
              toggleBranch({ shown: node.shown, sections: node.children })
            }
            focusedContainerId={focusedCalendarId}
            reparentDrag={reparentDrag}
          />
        ))}
      </div>

      <div className="sidebar__add-row">
        <button
          type="button"
          className="sidebar__add"
          onClick={() => setCreatePrompt({ kind: 'calendars' })}
        >
          + {t('sidebar.newCalendar')}
        </button>
        <button
          type="button"
          className="sidebar__add"
          onClick={onCreateTaskList}
        >
          + {t('sidebar.newTaskList')}
        </button>
        <button
          type="button"
          className="sidebar__add"
          onClick={() => setCreatePrompt({ kind: 'contacts' })}
        >
          + {t('sidebar.newContactList')}
        </button>
      </div>

      <section className="sidebar__section">
        <button
          type="button"
          className="sidebar__add"
          onClick={() => openSettings()}
        >
          {t('sidebar.openSettings')}
        </button>
      </section>

      {questionDialog}
      <PromptDialog
        isOpen={createPrompt !== null}
        onClose={() => setCreatePrompt(null)}
        onSubmit={submitCreatePrompt}
        title={t(prompted.title)}
        label={t('sidebar.createPrompt.nameLabel')}
        defaultValue={t(prompted.name, { n: prompted.there + 1 })}
        submitLabel={t('sidebar.createPrompt.submit')}
        colorField={
          // A task list is given its color once it is there.
          createPrompt !== null && createPrompt.kind !== 'tasks'
            ? {
                label: t('sidebar.createPrompt.colorLabel'),
                labels: colorLabels,
                noneLabel: t('sidebar.createPrompt.noColor'),
                defaultLabelId: null,
              }
            : undefined
        }
      />
      <ColorPickerModal
        isOpen={customColorFor !== null}
        onClose={() => setCustomColorFor(null)}
        initialHex={customColorFor?.initialHex}
        onResolve={applyCustomColor}
      />
    </aside>
  );
}

// ────────────────────────────────────────────────────────────────────────
// Flattened-tree model used for keyboard navigation
// ────────────────────────────────────────────────────────────────────────

type VisibleItem =
  | {
      kind: 'account' | 'section';
      key: string;
      label: string;
      parentKey: string | null;
      level: 1 | 2;
    }
  | {
      kind: 'leaf';
      key: string;
      label: string;
      parentKey: string;
      /** 3 for a section's direct child; +1 per nesting level. */
      level: number;
      /** True when this leaf nests child projects (Vikunja / Todoist) —
       *  drives the twisty + ArrowLeft/Right expand semantics. */
      hasChildren: boolean;
    };

function flattenTree(
  tree: AccountNode[],
  isExpanded: (key: string) => boolean,
): VisibleItem[] {
  const out: VisibleItem[] = [];
  const pushLeaf = (leaf: LeafNode, parentKey: string, level: number) => {
    out.push({
      kind: 'leaf',
      key: leaf.key,
      label: leaf.name,
      parentKey,
      level,
      hasChildren: leaf.children.length > 0,
    });
    if (leaf.children.length > 0 && isExpanded(leaf.key)) {
      for (const child of leaf.children) pushLeaf(child, leaf.key, level + 1);
    }
  };
  for (const account of tree) {
    out.push({
      kind: 'account',
      key: account.key,
      label: account.displayName,
      parentKey: null,
      level: 1,
    });
    if (!isExpanded(account.key)) continue;
    for (const section of account.children) {
      out.push({
        kind: 'section',
        key: section.key,
        label: section.kind,
        parentKey: account.key,
        level: 2,
      });
      if (!isExpanded(section.key)) continue;
      for (const leaf of section.children) pushLeaf(leaf, section.key, 3);
    }
  }
  return out;
}

// ────────────────────────────────────────────────────────────────────────
// Subtree rendering
// ────────────────────────────────────────────────────────────────────────

interface AccountSubtreeProps {
  account: AccountNode;
  /** What the adapter that owns this account's kind calls itself, resolved by
   *  the parent from the host's answer. The tree holds no table of provider
   *  names, and neither does the app. */
  kindName: string;
  expansion: ReturnType<typeof useSidebarExpansion>;
  focusedKey: string | null;
  onFocusKey: (key: string) => void;
  itemId: (key: string) => string;
  editing: Editing | null;
  draft: string;
  onDraftChange: (v: string) => void;
  onCancelEdit: (restoreFocus: boolean) => void;
  onCommitEdit: (restoreFocus: boolean) => Promise<void>;
  onEditKey: (e: KeyboardEvent<HTMLInputElement>) => void;
  onToggleLeaf: (leaf: LeafNode) => void;
  onToggleSection: (section: SectionNode) => void;
  onToggleAccount: (account: AccountNode) => void;
  focusedContainerId: string | null;
  reparentDrag: ReparentDrag;
  /** Present when this account has failing container refreshes — drives
   *  the warning glyph + the appended screen-reader description. */
  failure?: AccountFailure;
  /** This device holds no credentials for the account — it is not signed in
   *  here, so nothing is even attempted against the provider. */
  needsConnect?: boolean;
}

function AccountSubtree({
  account,
  kindName,
  failure,
  needsConnect,
  expansion,
  focusedKey,
  onFocusKey,
  itemId,
  editing,
  draft,
  onDraftChange,
  onCancelEdit,
  onCommitEdit,
  onEditKey,
  onToggleLeaf,
  onToggleSection,
  onToggleAccount,
  focusedContainerId,
  reparentDrag,
}: AccountSubtreeProps) {
  const { t, i18n } = useTranslation();
  const isOpen = expansion.isExpanded(account.key);
  const isEditing =
    editing?.kind === 'account' && editing.id === account.accountId;

  return (
    <div role="group" className="sidebar__account-group">
      <TreeRow
        id={itemId(account.key)}
        level={1}
        expanded={account.children.length > 0 ? isOpen : undefined}
        ariaChecked={ariaChecked(account.shown)}
        focused={focusedKey === account.key}
        onPointerSelect={() => onFocusKey(account.key)}
        onToggleSelect={() => onToggleAccount(account)}
        onToggleExpand={() =>
          expansion.setExpanded(account.key, !isOpen)
        }
        ariaLabel={
          t('sidebar.tree.accountLabel', {
            name: account.displayName,
            kind: kindName,
          }) +
          (needsConnect
            ? ' ' + t('sidebar.tree.needsConnect')
            : failure
              ? ' ' + say(failure.row, t, i18n.language)
              : '')
        }
        className="sidebar__row sidebar__row--account"
      >
        {isEditing ? (
          <RenameField
            value={draft}
            onChange={onDraftChange}
            onCommit={onCommitEdit}
            onCancel={onCancelEdit}
            onKeyDown={onEditKey}
            name={account.displayName}
          />
        ) : (
          <>
            <span className="sidebar__chevron" aria-hidden="true">
              {account.children.length === 0 ? '·' : isOpen ? '▾' : '▸'}
            </span>
            <span className="sidebar__name">{account.displayName}</span>
            {(needsConnect || failure) && (
              <span
                className="sidebar__refresh-error"
                aria-hidden="true"
                title={
                  needsConnect
                    ? t('sidebar.tree.needsConnect')
                    : say(failure?.row ?? [], t, i18n.language)
                }
              >
                ⚠️
              </span>
            )}
            <span className="sidebar__account-kind" aria-hidden="true">
              {kindName}
            </span>
          </>
        )}
      </TreeRow>
      {account.children.length === 0 && isOpen && (
        <div role="presentation" className="sidebar__empty-hint">
          {t('sidebar.tree.empty')}
        </div>
      )}
      {isOpen &&
        account.children.map((section) => (
          <SectionSubtree
            key={section.key}
            section={section}
            expansion={expansion}
            focusedKey={focusedKey}
            onFocusKey={onFocusKey}
            itemId={itemId}
            editing={editing}
            draft={draft}
            onDraftChange={onDraftChange}
            onCancelEdit={onCancelEdit}
            onCommitEdit={onCommitEdit}
            onEditKey={onEditKey}
            onToggleLeaf={onToggleLeaf}
            onToggleSection={onToggleSection}
            focusedContainerId={focusedContainerId}
            reparentDrag={reparentDrag}
          />
        ))}
    </div>
  );
}

interface SectionSubtreeProps {
  section: SectionNode;
  expansion: ReturnType<typeof useSidebarExpansion>;
  focusedKey: string | null;
  onFocusKey: (key: string) => void;
  itemId: (key: string) => string;
  editing: Editing | null;
  draft: string;
  onDraftChange: (v: string) => void;
  onCancelEdit: (restoreFocus: boolean) => void;
  onCommitEdit: (restoreFocus: boolean) => Promise<void>;
  onEditKey: (e: KeyboardEvent<HTMLInputElement>) => void;
  onToggleLeaf: (leaf: LeafNode) => void;
  onToggleSection: (section: SectionNode) => void;
  focusedContainerId: string | null;
  reparentDrag: ReparentDrag;
}

function SectionSubtree({
  section,
  expansion,
  focusedKey,
  onFocusKey,
  itemId,
  editing,
  draft,
  onDraftChange,
  onCancelEdit,
  onCommitEdit,
  onEditKey,
  onToggleLeaf,
  onToggleSection,
  focusedContainerId,
  reparentDrag,
}: SectionSubtreeProps) {
  const { t } = useTranslation();
  const isOpen = expansion.isExpanded(section.key);
  const sectionLabel =
    section.kind === 'calendars'
      ? t('sidebar.calendars')
      : section.kind === 'tasks'
        ? t('sidebar.taskLists')
        : t('sidebar.contactLists');

  return (
    <div role="group" className="sidebar__section-group">
      <TreeRow
        id={itemId(section.key)}
        level={2}
        expanded={section.children.length > 0 ? isOpen : undefined}
        ariaChecked={ariaChecked(section.shown)}
        focused={focusedKey === section.key}
        onPointerSelect={() => onFocusKey(section.key)}
        onToggleSelect={() => onToggleSection(section)}
        onToggleExpand={() =>
          expansion.setExpanded(section.key, !isOpen)
        }
        ariaLabel={t('sidebar.tree.sectionLabel', { name: sectionLabel })}
        className="sidebar__row sidebar__row--section"
      >
        <span className="sidebar__chevron" aria-hidden="true">
          {section.children.length === 0 ? '·' : isOpen ? '▾' : '▸'}
        </span>
        <span className="sidebar__name">{sectionLabel}</span>
      </TreeRow>
      {isOpen &&
        section.children.map((leaf) => (
          <LeafRow
            key={leaf.key}
            leaf={leaf}
            depth={0}
            expansion={expansion}
            focusedKey={focusedKey}
            onFocusKey={onFocusKey}
            itemId={itemId}
            editing={editing}
            draft={draft}
            onDraftChange={onDraftChange}
            onCancelEdit={onCancelEdit}
            onCommitEdit={onCommitEdit}
            onEditKey={onEditKey}
            onToggleLeaf={onToggleLeaf}
            focusedContainerId={focusedContainerId}
            reparentDrag={reparentDrag}
          />
        ))}
    </div>
  );
}

interface LeafRowProps {
  leaf: LeafNode;
  /** Nesting depth within the section: 0 for a direct child, +1 per
   *  level. Drives ARIA level (3 + depth) and the indentation. */
  depth: number;
  expansion: ReturnType<typeof useSidebarExpansion>;
  focusedKey: string | null;
  onFocusKey: (key: string) => void;
  itemId: (key: string) => string;
  editing: Editing | null;
  draft: string;
  onDraftChange: (v: string) => void;
  onCancelEdit: (restoreFocus: boolean) => void;
  onCommitEdit: (restoreFocus: boolean) => Promise<void>;
  onEditKey: (e: KeyboardEvent<HTMLInputElement>) => void;
  onToggleLeaf: (leaf: LeafNode) => void;
  /** Container id of the calendar currently in focus-mode (null when
   *  no focus is active). Used to mark the focused leaf visually so
   *  the user can see at a glance which row drives the main view. */
  focusedContainerId: string | null;
  reparentDrag: ReparentDrag;
}

function LeafRow({
  leaf,
  depth,
  expansion,
  focusedKey,
  onFocusKey,
  itemId,
  editing,
  draft,
  onDraftChange,
  onCancelEdit,
  onCommitEdit,
  onEditKey,
  onToggleLeaf,
  focusedContainerId,
  reparentDrag,
}: LeafRowProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { invalidateData, readWait, stepWriteWait } = useDialogState();
  const { calendars } = useCalendarStore();
  const [dropActive, setDropActive] = useState(false);
  // A drop on its way: a second one while it reads or writes would move it
  // twice.
  const dropping = useRef(false);
  // Move a dropped task into this list / a dropped event onto this
  // calendar (mouse affordance; the keyboard/SR path is the Move/Copy
  // dialog). The backend decides whether a cross-provider move is allowed.
  const { drop, questionDialog } = useTaskDrop();
  const handleTaskDrop = useCallback(
    (task: Task, listId: string) => {
      // No section: a drop onto a LIST names no place inside it, and
      // the section the task came from belongs to the list it left.
      drop(task, { list_id: listId, section_id: null });
    },
    [drop],
  );
  // Someone else's meeting dropped here declines it for the organizer, a new
  // appointment does not carry everything the old one has, and reminders this
  // calendar does not keep would not arrive: asked first, as in the move dialog
  // (Toni, 2026-11-30 and 2026-12-22; review round 5).
  const [dropAsk, setDropAsk] = useState<{
    event: CalendarEvent;
    calendarId: string;
    /** What was asked about is what is written. */
    prepared: PreparedAnew<CalendarEvent>;
    title: string;
    message: string;
    confirm: string;
  } | null>(null);
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);
  const handleEventDrop = useCallback(
    async (
      event: CalendarEvent,
      calendarId: string,
      asked: PreparedAnew<CalendarEvent> | null = null,
    ) => {
      if (event.calendar_id === calendarId) return; // already on this calendar
      // A calendar Aperio cannot write to keeps its appointments: a move
      // would leave a copy behind and say the original could not go.
      if (calendars.find((c) => c.id === event.calendar_id)?.read_only === true) {
        announce(t('views.readOnlyCalendar.moveRefused', { title: event.title }));
        return;
      }
      // Nor does one take an appointment dropped on it.
      const destination = calendars.find((c) => c.id === calendarId);
      if (destination?.read_only === true) {
        announce(
          t('views.readOnlyCalendar.dropRefused', {
            title: event.title,
            calendar: destination.name,
          }),
        );
        return;
      }
      if (dropping.current) return;
      const origin = calendars.find((c) => c.id === event.calendar_id);
      // In words, a provider's refusal included; a new series that may stand
      // says so, and not to do it again (210). A move saved in part — its
      // edit after the move did not follow — says that in its own words: it
      // stands in one calendar (#309).
      const failure = (err: unknown) =>
        err instanceof SeriesNotLoadedError
          ? t('dialogs.moveScope.seriesLoadFailed', { title: event.title })
          : (intoCalendarFailureText(err, 'copy', t) ??
            (eventWriteLeftover(err)?.leftover === 'created-may-stand'
              ? t('actions.moveMayStand', { title: event.title })
              : eventWriteErrorMessage(err, t)));
      let prepared = asked;
      if (prepared === null) {
        // The row the move writes, with what it loses: the whole series' (a
        // drop moves the series), not a changed occurrence's own (review round
        // 6).
        dropping.current = true;
        try {
          prepared = await readWait(failure)(() =>
            prepareWrite(event, { mode: 'move', source: origin, target: destination }),
          );
        } catch (err) {
          // Said in the dialog already where it waited.
          if (!shownInNotice(err)) announce(failure(err));
          return;
        } finally {
          dropping.current = false;
        }
        // A zone the calendar dropped on cannot store is said before
        // anything is asked, and nothing moves (K2).
        const refused = intoCalendarRefusalText(prepared.refusal, 'copy', t);
        if (refused) {
          announce(refused);
          return;
        }
        const ask = eventMoveQuestion(
          {
            target: destination,
            source: origin,
            prepared,
            mode: 'move',
            invitation: invitationMoveQuestion(origin, event),
          },
          t,
        );
        if (ask) {
          // The row may be gone by now, its section closed: nothing can ask
          // there any more, so it is said.
          if (shown.current) setDropAsk({ event, calendarId, prepared, ...ask });
          else announce(t('actions.moveDropped', { title: event.title }));
          return;
        }
      }
      dropping.current = true;
      try {
        const moved = await moveOrCopyEvent(event, calendarId, 'move', 'series', {
          wait: stepWriteWait(failure),
          target: destination,
          source: origin,
          prepared,
        });
        invalidateData();
        const nameOf = (id: string) => calendars.find((c) => c.id === id)?.name;
        // One date of a series was dragged, and all of them moved.
        const ofSeries = event.recurrence != null || isSeriesOccurrence(event);
        // An original that is still there is said (277).
        const said =
          originalKeptSentence(moved, nameOf, t) ??
          t(ofSeries ? 'sidebar.dnd.seriesMoved' : 'sidebar.dnd.eventMoved', {
            title: (ofSeries ? prepared.row : event).title,
          });
        announce(await withWaiting(said, [moved], t));
      } catch (err) {
        // A failure may have written at the target: it shows on the next read.
        invalidateData();
        // Said in the dialog already where it waited.
        if (!shownInNotice(err)) announce(failure(err));
      } finally {
        dropping.current = false;
      }
    },
    [invalidateData, announce, t, readWait, stepWriteWait, calendars],
  );
  const dndEnabled = leaf.kind === 'tasks' && reparentDrag.movable.has(leaf.containerId);
  const isEditing = editing?.kind === leaf.kind && editing.id === leaf.containerId;
  const isFocusTarget =
    leaf.kind === 'calendars' && leaf.containerId === focusedContainerId;
  // Nested task-list projects (Vikunja / Todoist) are both selectable
  // (own checkbox) and expandable (twisty). Flat lists have no children
  // and render exactly as before.
  const hasChildren = leaf.children.length > 0;
  const isOpen = expansion.isExpanded(leaf.key);

  // Item drops (separate from container reparenting): a task dropped on a
  // task-list row moves to that list; an event dropped on a calendar row
  // moves to that calendar. Accepted on any such row (not just local), so
  // the backend decides whether a cross-provider move is allowed.
  const itemDropType =
    leaf.kind === 'tasks'
      ? TASK_DND_TYPE
      : leaf.kind === 'calendars'
        ? EVENT_DND_TYPE
        : null;
  const dnd =
    dndEnabled || itemDropType !== null
      ? {
          // Only a list that can be moved is picked up.
          draggable: dndEnabled,
          onDragStart: dndEnabled
            ? (e: React.DragEvent) => {
                e.dataTransfer.effectAllowed = 'move';
                e.dataTransfer.setData('text/plain', leaf.containerId);
                reparentDrag.begin(leaf.containerId);
              }
            : undefined,
          onDragEnd: dndEnabled
            ? () => {
                reparentDrag.end();
                setDropActive(false);
              }
            : undefined,
          onDragOver: (e: React.DragEvent) => {
            const types = e.dataTransfer.types;
            const reparentOk =
              dndEnabled &&
              types.includes('text/plain') &&
              reparentDrag.canDropOn(leaf.containerId);
            const itemOk =
              itemDropType !== null && types.includes(itemDropType);
            if (!reparentOk && !itemOk) return;
            // preventDefault marks this row a valid drop target.
            e.preventDefault();
            e.dataTransfer.dropEffect = 'move';
            if (!dropActive) setDropActive(true);
          },
          onDragLeave: () => {
            if (dropActive) setDropActive(false);
          },
          onDrop: (e: React.DragEvent) => {
            e.preventDefault();
            setDropActive(false);
            const types = e.dataTransfer.types;
            if (
              dndEnabled &&
              types.includes('text/plain') &&
              reparentDrag.canDropOn(leaf.containerId)
            ) {
              reparentDrag.drop(leaf.containerId);
              return;
            }
            if (leaf.kind === 'tasks') {
              const task = readTaskDrag(e.dataTransfer);
              if (task) void handleTaskDrop(task, leaf.containerId);
            } else if (leaf.kind === 'calendars') {
              const event = readEventDrag(e.dataTransfer);
              if (event) void handleEventDrop(event, leaf.containerId);
            }
          },
        }
      : undefined;

  return (
    <>
      <TreeRow
        id={itemId(leaf.key)}
        level={3 + depth}
        expanded={hasChildren ? isOpen : undefined}
        ariaChecked={leaf.selected ? 'true' : 'false'}
        focused={focusedKey === leaf.key}
        onPointerSelect={() => onFocusKey(leaf.key)}
        onToggleSelect={() => onToggleLeaf(leaf)}
        onToggleExpand={
          hasChildren
            ? () => expansion.setExpanded(leaf.key, !isOpen)
            : undefined
        }
        dnd={dnd}
        dropActive={dropActive}
        className={
          'sidebar__row sidebar__row--leaf' +
          (isFocusTarget ? ' sidebar__row--focus-target' : '')
        }
        style={
          {
            ...(leaf.colorHex ? { '--container-color': leaf.colorHex } : {}),
            '--tree-depth': depth,
          } as React.CSSProperties
        }
      >
        {isEditing ? (
          <RenameField
            value={draft}
            onChange={onDraftChange}
            onCommit={onCommitEdit}
            onCancel={onCancelEdit}
            onKeyDown={onEditKey}
            name={leaf.name}
            hasAnother={!leaf.isOwn && leaf.kind !== 'contacts'}
          />
        ) : (
          <>
            {hasChildren && (
              <span className="sidebar__chevron" aria-hidden="true">
                {isOpen ? '▾' : '▸'}
              </span>
            )}
            <span className="sidebar__swatch" aria-hidden="true" />
            <span className="sidebar__name">{leaf.name}</span>
          </>
        )}
      </TreeRow>
      {hasChildren &&
        isOpen &&
        leaf.children.map((child) => (
          <LeafRow
            key={child.key}
            leaf={child}
            depth={depth + 1}
            expansion={expansion}
            focusedKey={focusedKey}
            onFocusKey={onFocusKey}
            itemId={itemId}
            editing={editing}
            draft={draft}
            onDraftChange={onDraftChange}
            onCancelEdit={onCancelEdit}
            onCommitEdit={onCommitEdit}
            onEditKey={onEditKey}
            onToggleLeaf={onToggleLeaf}
            focusedContainerId={focusedContainerId}
            reparentDrag={reparentDrag}
          />
        ))}
      {questionDialog}
      {dropAsk && (
        <ConfirmDialog
          isOpen
          onClose={() => setDropAsk(null)}
          onConfirm={() => {
            // Once the question has handed the focus back: a move may open
            // "please wait".
            const { event, calendarId, prepared } = dropAsk;
            setDropAsk(null);
            requestAnimationFrame(() =>
              requestAnimationFrame(() => void handleEventDrop(event, calendarId, prepared)),
            );
          }}
          title={dropAsk.title}
          message={dropAsk.message}
          confirmLabel={dropAsk.confirm}
        />
      )}
    </>
  );
}

interface TreeRowProps {
  id: string;
  /** ARIA level: 1 account, 2 section, 3 leaf, 4+ nested task list. */
  level: number;
  /** Undefined ⇒ no twisty; row has no expand/collapse semantic. */
  expanded?: boolean;
  ariaChecked: 'true' | 'false' | 'mixed';
  focused: boolean;
  onPointerSelect: () => void;
  onToggleSelect: () => void;
  onToggleExpand?: () => void;
  ariaLabel?: string;
  className?: string;
  style?: React.CSSProperties;
  /** Reparent drag-and-drop handlers, spread onto the row. Present
   *  only on draggable rows (local task lists). */
  dnd?: Pick<
    React.HTMLAttributes<HTMLDivElement>,
    | 'draggable'
    | 'onDragStart'
    | 'onDragEnd'
    | 'onDragOver'
    | 'onDragLeave'
    | 'onDrop'
  >;
  /** True while a valid drag hovers this row — draws the drop ring. */
  dropActive?: boolean;
  children: React.ReactNode;
}

/**
 * One row in the tree. Renders an element with `role="treeitem"`,
 * the right `aria-level`, `aria-expanded` (where applicable), and
 * `aria-checked` for the tristate selection.
 *
 * Mouse interactions:
 *
 *   - clicking the chevron area (`.sidebar__chevron`) expands /
 *     collapses; clicking the rest toggles the checkbox.
 *
 * We don't put a `tabIndex` on the row — the parent tree owns the
 * single tab stop. Setting `data-focused="true"` lets the stylesheet
 * draw the visible focus ring on the right row.
 */
function TreeRow({
  id,
  level,
  expanded,
  ariaChecked,
  focused,
  onPointerSelect,
  onToggleSelect,
  onToggleExpand,
  ariaLabel,
  className,
  style,
  dnd,
  dropActive,
  children,
}: TreeRowProps) {
  return (
    <div
      id={id}
      role="treeitem"
      aria-level={level}
      aria-expanded={expanded}
      aria-checked={ariaChecked}
      aria-label={ariaLabel}
      data-focused={focused || undefined}
      className={
        (className ?? '') + (dropActive ? ' sidebar__row--drop-target' : '')
      }
      style={style}
      {...dnd}
      onClick={(e) => {
        // Buttons inside the row handle their own clicks (rename /
        // delete / chevron-area). The fall-through reaches a generic
        // toggle.
        const target = e.target as HTMLElement;
        if (target.closest('button, input')) return;
        onPointerSelect();
        if (
          onToggleExpand &&
          target.closest('.sidebar__chevron')
        ) {
          onToggleExpand();
          return;
        }
        onToggleSelect();
      }}
    >
      {children}
    </div>
  );
}

function ariaChecked(shown: HowMuchShown): 'true' | 'false' | 'mixed' {
  return ({ all: 'true', some: 'mixed', none: 'false' } as const)[shown];
}

// ────────────────────────────────────────────────────────────────────────
// Inline rename field
// ────────────────────────────────────────────────────────────────────────

function RenameField({
  value,
  onChange,
  onCommit,
  onCancel,
  onKeyDown,
  name,
  hasAnother = false,
}: {
  value: string;
  onChange: (v: string) => void;
  onCommit: (restoreFocus: boolean) => void;
  onCancel: (restoreFocus: boolean) => void;
  onKeyDown: (e: KeyboardEvent<HTMLInputElement>) => void;
  /** What it is called now. */
  name: string;
  /** Whether an empty name gives back the one it has at its provider. */
  hasAnother?: boolean;
}) {
  const { t } = useTranslation();
  const ariaLabel = t(hasAnother ? 'sidebar.renameInputLabel' : 'sidebar.renameOwnInputLabel', {
    name,
  });
  const hint = t(hasAnother ? 'sidebar.renameHint' : 'sidebar.renameOwnHint');
  return (
    <div className="sidebar__rename">
      {/* Input + actions share the top row so the input keeps the full
          width and the edited text stays visible; the (long) hint drops
          to its own line below instead of squeezing the input to zero. */}
      <div className="sidebar__rename-controls">
        <input
          type="text"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={onKeyDown}
          onBlur={() => onCommit(false)}
          aria-label={ariaLabel}
          autoFocus
          className="sidebar__rename-input"
        />
        <button
          type="button"
          className="sidebar__rename-action"
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => onCommit(true)}
          aria-label={ariaLabel}
        >
          ✓
        </button>
        <button
          type="button"
          className="sidebar__rename-action"
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => onCancel(true)}
          aria-label={ariaLabel}
        >
          ✕
        </button>
      </div>
      <span className="sidebar__rename-hint" aria-hidden="true">
        {hint}
      </span>
    </div>
  );
}

