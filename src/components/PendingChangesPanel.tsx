import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  decidePendingChange,
  discardPendingChange,
  goesBy,
  onHostEvent,
  type OpensItem,
  pausePendingChanges,
  type PendingAccountRow,
  type PendingActions,
  pendingChanges,
  type PendingEntry,
  type PendingList,
  retryPendingChange,
  say,
  writeErrorMessage,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { getContacts, getEventById } from '../api/client';
import { useDialogState } from '../state/dialogStateContext';
import { ConfirmDialog } from './ConfirmDialog';
import { SettingsSelectorDetail } from './SettingsSelectorDetail';
import { readTaskNow } from './silentTaskBatch';

/** Module scope so the memos inside the shared selector stay stable. */
const entryId = (entry: PendingEntry): string => entry.id;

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
 * The host says what there is, what can be done with it and what became of that
 * (`host_core::pending_words`); this page only lays it out. One listbox, in
 * which each entry's name says what it does, where it stands and when it goes;
 * its detail holds the sentences and the buttons. The list follows the changes
 * by itself, so a button can vanish while the focus is on it: the focus then
 * goes to the list, or to the first line once that is empty.
 */
export function PendingChangesPanel() {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { openContactDialog, openEventDialog, openTaskDialog } = useDialogState();
  const { language } = i18n;

  const [list, setList] = useState<PendingList | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [acting, setActing] = useState<Acting | null>(null);
  const [discarding, setDiscarding] = useState<PendingEntry | null>(null);

  const panelRef = useRef<HTMLDivElement>(null);
  const introRef = useRef<HTMLParagraphElement>(null);
  const loads = useRef(0);
  /** The newest read. */
  const latest = useRef<Promise<void>>(Promise.resolve());

  const read = useCallback(async () => {
    const mine = ++loads.current;
    try {
      const changes = await pendingChanges(language);
      if (mine !== loads.current) return;
      setList(changes);
      setLoadError(null);
    } catch (err) {
      if (mine !== loads.current) return;
      console.warn('listing the pending changes failed', err);
      setLoadError(t('pendingChanges.loadError', { reason: writeErrorMessage(err, t) }));
    }
  }, [language, t]);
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
    const stop = onHostEvent('pending_changes', () => void load());
    return () => {
      stop();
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

  const inWords = (message: Parameters<typeof say>[0]) => say(message, t, language);
  const groups = useMemo(
    () =>
      (list?.groups ?? []).map(({ account_id, name, entries }) => ({
        id: account_id,
        label: name,
        items: entries,
      })),
    [list],
  );

  /** Do something with an entry or an account, show what is there afterwards, and
   *  say how it went: `work` answers with the sentence, if there is one. */
  const act = useCallback(
    async (on: Acting, work: () => Promise<string | null>) => {
      setActing(on);
      try {
        const said = await work();
        await load();
        if (said) announce(said);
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

  const retry = ({ id, can }: PendingEntry) => {
    announce(t('pendingChanges.retrying'));
    void act({ id, can, sending: true }, async () => inWords((await retryPendingChange(id)).said));
  };
  /** The entry goes: the list stands on its neighbour then. */
  const leaving = (id: string) => {
    const ids = groups.flatMap((group) => group.items.map(entryId));
    const at = ids.indexOf(id);
    opensAt = ids[at + 1] ?? ids[at - 1] ?? null;
  };
  const drop = ({ id, can }: PendingEntry) =>
    void act({ id, can }, async () => {
      leaving(id);
      return inWords(await discardPendingChange(id));
    });
  const decide = ({ id, can }: PendingEntry, mine: boolean) =>
    void act({ id, can }, async () => {
      if (!mine) leaving(id);
      return inWords(await decidePendingChange(id, mine));
    });
  /** Open `item` as it is now; `false` where there is none. */
  const openItem = async (item: OpensItem): Promise<boolean> => {
    if (item.of === 'contact') {
      const contact = (await getContacts(item.list_id)).find((row) => goesBy(row, item.id));
      if (contact) openContactDialog(contact);
      return contact != null;
    }
    if (item.of === 'event') {
      const event = await getEventById(item.id, item.calendar_id);
      if (event) openEventDialog(event);
      return event != null;
    }
    const task = await readTaskNow(item);
    if (task) openTaskDialog(task);
    return task != null;
  };
  const open = ({ id, can, title }: PendingEntry, item: OpensItem) =>
    void act({ id, can }, async () =>
      (await openItem(item)) ? null : t('pendingChanges.itemGone', { title: inWords(title) }),
    );
  const pause = ({ account_id: id, name, paused }: PendingAccountRow) =>
    void act({ id }, async () => {
      await pausePendingChanges(id, !paused);
      const said = paused ? 'resumedNow' : 'pausedNow';
      return t(`pendingChanges.account.${said}`, { account: name });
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
      ) : list.groups.length === 0 ? (
        <FocusableNote className="form__hint">{t('pendingChanges.empty')}</FocusableNote>
      ) : (
        <SettingsSelectorDetail<PendingEntry>
          groups={groups}
          getItemId={entryId}
          getItemName={(entry) => inWords(entry.title)}
          getItemSummary={(entry) => inWords(entry.summary)}
          getItemBadge={(entry) => inWords(entry.summary)}
          preferredItemId={opensAt}
          onSelectionChange={rememberEntry}
          selectorLabel={t('pendingChanges.listLabel')}
          optionLabel={({ account, name, summary }) =>
            t('pendingChanges.optionLabel', { account, name, summary })
          }
          detailHeading={({ name }) => name}
          detailHeadingLevel={4}
          renderDetail={(entry) => {
            const now = acting?.id === entry.id ? acting : null;
            const can = now?.can ?? entry.can;
            const { keep_mine: mine, keep_theirs: theirs, open: item } = can;
            return (
              <>
                <FocusableNote>
                  {now?.sending ? t('pendingChanges.retrying') : inWords(entry.standing)}
                </FocusableNote>
                {entry.parts.length > 0 && (
                  <FocusableNote className="pending-panel__parts">
                    {entry.parts.map(inWords).join('\n')}
                  </FocusableNote>
                )}
                {entry.cannot_keep && <FocusableNote>{inWords(entry.cannot_keep)}</FocusableNote>}
                <div className="settings-panel__actions">
                  {can.retry && button(t('pendingChanges.retry'), () => retry(entry))}
                  {mine && button(inWords(mine), () => decide(entry, true))}
                  {theirs && button(inWords(theirs), () => decide(entry, false))}
                  {item &&
                    button(t(`pendingChanges.open.${item.of}`), () => open(entry, item))}
                  {can.discard && button(t('pendingChanges.discard'), () => setDiscarding(entry))}
                  {can.remove && button(t('pendingChanges.remove'), () => drop(entry))}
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
            const { account_id, name, paused, state } = account;
            const press = paused ? 'pendingChanges.account.resume' : 'pendingChanges.account.pause';
            return (
              <div key={account_id} className="settings-panel">
                {state && <FocusableNote>{`${name}: ${inWords(state)}`}</FocusableNote>}
                {button(t(press, { account: name }), () => pause(account))}
              </div>
            );
          })}
        </section>
      )}

      <ConfirmDialog
        isOpen={discarding !== null}
        onClose={() => setDiscarding(null)}
        onConfirm={() => {
          if (discarding) drop(discarding);
        }}
        title={t('pendingChanges.discardTitle')}
        message={inWords(discarding?.can.discard ?? [])}
        confirmLabel={t('pendingChanges.discard')}
      />
    </div>
  );
}
