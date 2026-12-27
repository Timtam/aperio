import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useTranslation } from 'react-i18next';
import {
  accountOfChange,
  decidedSentence,
  discardedSentence,
  goesBy,
  parseDayKey,
  pendingAccountState,
  pendingActions,
  pendingCannotKeep,
  pendingChoices,
  pendingDiscardMessage,
  pendingGroups,
  pendingParts,
  pendingStateText,
  pendingSubject,
  pendingSummary,
  pendingTitle,
  retriedSentence,
  standsNowSentence,
  writeErrorMessage,
  type PendingActions,
  type PendingWords,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  decidePendingChange,
  discardPendingChange,
  getContacts,
  getEventById,
  listAccounts,
  pausePendingChanges,
  pendingChanges,
  retryPendingChange,
} from '../api/client';
import type { Account, PendingAccount, PendingChange, PendingChanges } from '../api/types';
import { getContactListDisplayName } from '../intl/contactList';
import { useDateFormat } from '../intl/dateFormat';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { useTaskCascadeEnabled } from '../state/taskCascadeContext';
import { ConfirmDialog } from './ConfirmDialog';
import { SettingsSelectorDetail } from './SettingsSelectorDetail';
import { readTaskNow } from './silentTaskBatch';

/** Module scope so the memos inside the shared selector stay stable. */
const changeId = (change: PendingChange): string => change.id;

/** Where the list opens: the entry last looked at, since opening its item
 *  unmounts the settings, or the one beside an entry you took out. */
let opensAt: string | null = null;
const rememberEntry = (id: string | null) => {
  if (id != null) opensAt = id;
};

/** What is being done, and with which entry or account. */
interface Acting {
  id: string;
  /** What the entry offered when its button was pressed. The button stays until
   *  that is over, also where the change is on its way meanwhile and offers less:
   *  it holds the focus. */
  can?: PendingActions;
  /** It is being sent. */
  sending?: boolean;
}

/**
 * Settings → Pending changes: what has not reached its provider yet, what needs
 * your decision, and the last changes that arrived
 * (`DESIGN-write-operations.md` §9.4.7).
 *
 * The rules are the core's, and the words are shared with the phone
 * (`shared/pendingChanges.ts`); this page only lays them out. One listbox, in
 * which each entry's name says what it does, where it stands and when it goes;
 * its detail holds the sentences and the buttons. The list follows the changes
 * by itself, so a button can vanish while the focus is on it: the focus then
 * goes to the list, or to the first line once that is empty.
 */
export function PendingChangesPanel() {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const fmt = useDateFormat();
  const { calendars, colorLabels, contactLists, sectionsByList, taskLists } = useCalendarStore();
  const { openContactDialog, openEventDialog, openTaskDialog } = useDialogState();
  const { priorityScale } = useTaskCascadeEnabled();

  const [list, setList] = useState<PendingChanges | null>(null);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [acting, setActing] = useState<Acting | null>(null);
  const [discarding, setDiscarding] = useState<PendingChange | null>(null);

  const panelRef = useRef<HTMLDivElement>(null);
  const introRef = useRef<HTMLParagraphElement>(null);
  const loads = useRef(0);
  /** The newest read. */
  const latest = useRef<Promise<void>>(Promise.resolve());

  /** The list as last read, for what an action says once it is over. */
  const listNow = useRef<PendingChanges | null>(null);

  const read = useCallback(async () => {
    const mine = ++loads.current;
    try {
      const [changes, known] = await Promise.all([pendingChanges(), listAccounts(i18n.language)]);
      if (mine !== loads.current) return;
      listNow.current = changes;
      setList(changes);
      setAccounts(known);
      setLoadError(null);
    } catch (err) {
      if (mine !== loads.current) return;
      console.warn('listing the pending changes failed', err);
      setLoadError(t('pendingChanges.loadError', { reason: writeErrorMessage(err, t) }));
    }
  }, [i18n.language, t]);
  /** Read the list again. Where a later read overtakes this one, it is over once
   *  that is. */
  const load = useCallback(async () => {
    latest.current = read();
    let waited: Promise<void>;
    do {
      waited = latest.current;
      await waited;
    } while (waited !== latest.current);
  }, [read]);

  useEffect(() => {
    void load();
    let unlisten: (() => void) | undefined;
    let gone = false;
    listen('pending-changes', () => void load())
      .then((stop) => {
        if (gone) stop();
        else unlisten = stop;
      })
      .catch((err) => console.warn('pending-changes listen failed', err));
    return () => {
      gone = true;
      unlisten?.();
      // A read still on its way belongs to nobody.
      loads.current += 1;
    };
  }, [load]);

  // The list follows the changes by itself, and the button in use goes with its
  // entry, also while the question opened from it stands before it. The browser
  // then leaves the focus on the page's body, where a screen reader drops out of
  // the dialog.
  const focusWithin = useRef(false);
  useEffect(() => {
    // Behind the question's own return of the focus.
    queueMicrotask(() => {
      if (!focusWithin.current) return;
      const at = document.activeElement;
      if (at != null && at !== document.body) return;
      const listbox = panelRef.current?.querySelector<HTMLElement>('[role="listbox"]');
      (listbox ?? introRef.current)?.focus({ preventScroll: true });
    });
  }, [list, discarding, acting]);

  const words = useMemo<PendingWords>(() => {
    const isToday = (at: Date) => at.toDateString() === new Date().toDateString();
    return {
      t,
      language: i18n.language,
      moment: (ms) => {
        const at = new Date(ms);
        return fmt.format(at, isToday(at) ? 'p' : 'PPp');
      },
      day: (key) => {
        const day = parseDayKey(key);
        return day ? fmt.format(day, 'PPP') : key;
      },
      scale: priorityScale,
      names: {
        list: (id) => taskLists.find((list) => list.id === id)?.name,
        calendar: (id) => calendars.find((calendar) => calendar.id === id)?.name,
        book: (id) => {
          const book = contactLists.find((list) => list.id === id);
          return book && getContactListDisplayName(book, t);
        },
        section: (id) =>
          Object.values(sectionsByList)
            .flat()
            .find((section) => section.id === id)?.name,
        colour: (id) => colorLabels.find((label) => label.id === id)?.name,
      },
    };
  }, [
    calendars,
    colorLabels,
    contactLists,
    fmt,
    i18n.language,
    priorityScale,
    sectionsByList,
    t,
    taskLists,
  ]);

  const groups = useMemo(() => (list ? pendingGroups(list, accounts) : []), [accounts, list]);

  /** Do something with an entry or an account, show what is there afterwards, and
   *  say how it went: `work` answers with the sentence, made from that list. */
  const act = useCallback(
    async (
      on: Acting,
      work: () => Promise<((now: PendingChanges | null) => string) | null>,
    ) => {
      setActing(on);
      try {
        const say = await work();
        await load();
        if (say) announce(say(listNow.current));
      } catch (err) {
        console.warn('a pending change could not be handled', err);
        await load();
        announce(t('pendingChanges.failed', { reason: writeErrorMessage(err, t) }), 'assertive');
      } finally {
        setActing(null);
      }
    },
    [announce, load, t],
  );

  /** `change` with the buttons it has now. */
  const on = (change: PendingChange): Acting => ({
    id: change.id,
    can: pendingActions(change),
  });
  const retry = (change: PendingChange) => {
    announce(t('pendingChanges.retrying'));
    void act({ ...on(change), sending: true }, async () => {
      const after = await retryPendingChange(change.id);
      return () => retriedSentence(after, words);
    });
  };
  /** The entry goes: the list stands on its neighbour then. */
  const leaving = (change: PendingChange) => {
    const ids = groups.flatMap((group) => group.items.map(changeId));
    const at = ids.indexOf(change.id);
    opensAt = ids[at + 1] ?? ids[at - 1] ?? null;
  };
  const discard = (change: PendingChange, action: 'discard' | 'remove') =>
    void act(on(change), async () => {
      leaving(change);
      const done = await discardPendingChange(change.id);
      return (now) => {
        if (!done) return standsNowSentence(change.id, now, words);
        return action === 'remove'
          ? t('pendingChanges.removed')
          : discardedSentence(change, now, words);
      };
    });
  const decide = (change: PendingChange, mine: boolean) =>
    void act(on(change), async () => {
      if (!mine) leaving(change);
      const done = await decidePendingChange(change.id, mine);
      return (now) =>
        done
          ? decidedSentence(change, mine, now, words)
          : standsNowSentence(change.id, now, words);
    });
  /** Open the item of `change` as it is now; `false` where there is none. */
  const openItem = async (change: PendingChange): Promise<boolean> => {
    const { item_id: id, list_id } = change;
    if (id == null) return false;
    if (pendingSubject(change) === 'contact') {
      const contact = (await getContacts(list_id)).find((row) => goesBy(row, id));
      if (contact) openContactDialog(contact);
      return contact != null;
    }
    if (pendingSubject(change) === 'event') {
      const event = await getEventById(id, list_id);
      if (event) openEventDialog(event);
      return event != null;
    }
    const task = await readTaskNow({ id, list_id });
    if (task) openTaskDialog(task);
    return task != null;
  };
  const open = (change: PendingChange) =>
    void act(on(change), async () => {
      if (await openItem(change)) return null;
      return () => t('pendingChanges.itemGone', { title: pendingTitle(change, words) });
    });
  const pause = (account: PendingAccount, name: string) =>
    void act({ id: account.account_id }, async () => {
      await pausePendingChanges(account.account_id, !account.paused);
      const said = account.paused ? 'resumedNow' : 'pausedNow';
      return () => t(`pendingChanges.account.${said}`, { account: name });
    });

  /** A button that stays where it is while something is being done: disabled for
   *  real, it would drop the focus. */
  const button = (label: string, onPress: () => void) => (
    <button
      type="button"
      aria-disabled={acting !== null}
      onClick={() => {
        if (acting === null) onPress();
      }}
    >
      {label}
    </button>
  );

  const nameOf = (id: string) =>
    accounts.find((account) => account.id === id)?.display_name ??
    list?.changes.find((change) => change.account_id === id)?.account_name ??
    id;

  return (
    <div
      className="settings-panel"
      ref={panelRef}
      onFocus={() => {
        focusWithin.current = true;
      }}
      onBlur={(e) => {
        // Without a target the window lost the focus, or the element is gone.
        const to = e.relatedTarget;
        if (to instanceof Node && !e.currentTarget.contains(to)) focusWithin.current = false;
      }}
    >
      <h3>{t('pendingChanges.title')}</h3>
      <FocusableNote ref={introRef} className="form__hint">
        {t('pendingChanges.intro')}
      </FocusableNote>
      {loadError && <FocusableNote className="form__error">{loadError}</FocusableNote>}
      {list == null ? (
        !loadError && (
          <FocusableNote className="form__hint">{t('pendingChanges.loading')}</FocusableNote>
        )
      ) : list.changes.length === 0 ? (
        <FocusableNote className="form__hint">{t('pendingChanges.empty')}</FocusableNote>
      ) : (
        <SettingsSelectorDetail<PendingChange>
          groups={groups}
          getItemId={changeId}
          getItemName={(change) => pendingTitle(change, words)}
          getItemSummary={(change) =>
            pendingSummary(change, accountOfChange(list, change), words)
          }
          getItemBadge={(change) => pendingSummary(change, accountOfChange(list, change), words)}
          preferredItemId={opensAt}
          onSelectionChange={rememberEntry}
          selectorLabel={t('pendingChanges.listLabel')}
          optionLabel={({ account, name, summary }) =>
            t('pendingChanges.optionLabel', { account, name, summary })
          }
          detailHeading={({ name }) => name}
          detailHeadingLevel={4}
          renderDetail={(change) => {
            const now = acting?.id === change.id ? acting : null;
            const can = now?.can ?? pendingActions(change);
            const parts = pendingParts(change, words);
            const cannotKeep = pendingCannotKeep(change, words);
            const choices = pendingChoices(change, t);
            return (
              <>
                <FocusableNote>
                  {now?.sending
                    ? t('pendingChanges.retrying')
                    : pendingStateText(change, accountOfChange(list, change), words)}
                </FocusableNote>
                {parts.length > 0 && (
                  <FocusableNote className="pending-panel__parts">{parts.join('\n')}</FocusableNote>
                )}
                {cannotKeep && <FocusableNote>{cannotKeep}</FocusableNote>}
                <div className="settings-panel__actions">
                  {can.retry && button(t('pendingChanges.retry'), () => retry(change))}
                  {can.keepMine && button(choices.mine, () => decide(change, true))}
                  {can.decide && button(choices.theirs, () => decide(change, false))}
                  {can.open &&
                    button(t(`pendingChanges.open.${pendingSubject(change)}`), () => open(change))}
                  {can.discard && button(t('pendingChanges.discard'), () => setDiscarding(change))}
                  {can.remove &&
                    button(t('pendingChanges.remove'), () =>
                      discard(change, 'remove'),
                    )}
                </div>
              </>
            );
          }}
        />
      )}

      {list != null && list.accounts.length > 0 && (
        <section aria-label={t('pendingChanges.account.heading')}>
          <h4>{t('pendingChanges.account.heading')}</h4>
          {list.accounts.map((account) => {
            const name = nameOf(account.account_id);
            const state = pendingAccountState(account, words);
            return (
              <div key={account.account_id} className="settings-panel">
                {state && <FocusableNote>{`${name}: ${state}`}</FocusableNote>}
                {button(
                  t(
                    account.paused
                      ? 'pendingChanges.account.resume'
                      : 'pendingChanges.account.pause',
                    { account: name },
                  ),
                  () => pause(account, name),
                )}
              </div>
            );
          })}
        </section>
      )}

      <ConfirmDialog
        isOpen={discarding !== null}
        onClose={() => setDiscarding(null)}
        onConfirm={() => {
          if (discarding) discard(discarding, 'discard');
        }}
        title={t('pendingChanges.discardTitle')}
        message={discarding ? pendingDiscardMessage(discarding, words) : ''}
        confirmLabel={t('pendingChanges.discard')}
      />
    </div>
  );
}
