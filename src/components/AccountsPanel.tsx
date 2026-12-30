import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  noticeRead,
  readErrorMessage,
  say,
  type AdapterKindInfo,
  type PrivacyNotice,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  listAccounts,
  listAccountsMissingCredentials,
  listAdapterKinds,
} from '../api/client';
import type { AccountRow, AdapterKind } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { useAccountActions } from '../state/useAccountActions';
import { useAccountForm } from '../state/useAccountForm';
import { useContainerActions } from '../state/useContainerActions';
import { useQuestions } from '../state/useQuestions';
import { useRefreshFailures } from '../state/useRefreshFailures';
import { AccountEditDialog } from './AccountEditDialog';
import { AccountFormButtons } from './AccountFormButtons';
import { AccountSchemaForm } from './AccountSchemaForm';
import { ContactsPrivacyNoticeModal } from './ContactsPrivacyNoticeModal';

/**
 * Account management panel (DESIGN.md §6.2 / §6.4). Rendered inside
 * the Settings dialog's `role="tabpanel"`. The standalone Modal
 * wrapper moved up to SettingsDialog — global configuration lives
 * behind one entry point now.
 *
 * Two halves stacked vertically:
 *   - top: existing accounts with a Delete button each
 *   - bottom: "add account" form
 */

export function AccountsPanel() {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  // Which accounts cannot be read, and what of them.
  const failures = useRefreshFailures();
  // The store owns the calendar / task-list catalog the sidebar
  // renders from. We have to nudge it manually after creating or
  // deleting an account — otherwise the new account's calendars
  // wouldn't show up until something else triggers a store refresh.
  const {
    refreshCalendars,
    refreshTaskLists,
    refreshContactLists,
    refreshAccounts,
  } = useCalendarStore();
  // §19.11 step 8 — manual entry point for the "Konten verbinden"
  // wizard. The auto-popup only fires right after accept_remote;
  // when an external account is added on another device and
  // arrives here via a regular sync round it has no path back to
  // the wizard. This panel surfaces the reconnect call site for
  // every account whose secret slot is empty on this device.
  const { openSyncAccountsConnect, dataVersion } = useDialogState();
  const { renameAccount } = useContainerActions();
  const actions = useAccountActions();
  const { begin, questionDialog } = useQuestions();

  const [accounts, setAccounts] = useState<AccountRow[]>([]);
  /** Account ids that don't have a credential in the OS keychain.
   *  Drives the banner above the listbox + a "(needs credentials)"
   *  suffix in each affected row's aria-label. Empty set ⇒ no UI
   *  surface, panel renders like before. */
  const [missingIds, setMissingIds] = useState<Set<string>>(() => new Set());
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  /** What Aperio keeps of contacts, shown once after the first account that has some. */
  const [notice, setNotice] = useState<PrivacyNotice | null>(null);

  // Empty until the host answers: the picker cannot preselect an adapter
  // before it knows which exist. Set to the first offered kind once it does.
  const [kind, setKind] = useState<AdapterKind>('');
  const [displayName, setDisplayName] = useState('');
  const [submitting, setSubmitting] = useState(false);
  /** The kinds a new account may be created with, straight from the host. Empty until its
   *  first answer arrives; the picker has nothing to offer until then. */
  const [offeredKinds, setOfferedKinds] = useState<AdapterKindInfo[]>([]);

  /** What the chosen adapter asks for, and what is typed there. */
  const open = useAccountForm({ kind }, setError);

  // The account being edited in the schema-driven edit dialog, or null.
  const [editingAccount, setEditingAccount] = useState<AccountRow | null>(null);

  const refresh = useCallback(() => {
    setLoading(true);
    setError(null);
    listAccounts(i18n.language)
      .then(setAccounts)
      .catch((err) => {
        setError(readErrorMessage(err, t));
      })
      .finally(() => setLoading(false));
    // Re-probe the missing-credentials set in parallel. Failures
    // are logged but don't tank the panel — the banner is purely
    // additive, the list of accounts itself is what matters.
    listAccountsMissingCredentials(i18n.language)
      .then((missing) =>
        setMissingIds(new Set(missing.map((acc) => acc.id))),
      )
      .catch((err) => {
        console.warn('list_accounts_missing_credentials failed', err);
        setMissingIds(new Set());
      });
    // The language is part of the request: each row carries its own
    // adapter's name, resolved by the backend in the language asked for.
  }, [i18n.language, t]);

  // The panel mounts when the user lands on its tab, so "on mount" is
  // the right moment to fetch — no need to gate on an `isOpen` flag any
  // more (the host SettingsDialog handles open/close).
  useEffect(() => {
    refresh();
  }, [refresh]);

  // The adapter list is a property of the installed plugins, so it is fetched
  // rather than declared. Re-fetched on `dataVersion` because enabling or
  // disabling a plugin in Settings changes the answer.
  useEffect(() => {
    let cancelled = false;
    listAdapterKinds(i18n.language)
      .then((kinds) => {
        if (cancelled) return;
        // The storage backends too: a sync target is an account as well, added
        // here and then picked in the sync settings. Not one its plugin only
        // adopted, which has no adapter left to create one against.
        const creatable = kinds.filter((entry) => entry.offered);
        setOfferedKinds(creatable);
        // Preselect the first one, but never overwrite a choice the user has
        // already made — this effect re-runs whenever a plugin is toggled.
        setKind((current) =>
          creatable.some((entry) => entry.kind === current)
            ? current
            : (creatable[0]?.kind ?? ''),
        );
      })
      .catch((err) => {
        console.warn('list_adapter_kinds failed', err);
      });
    return () => {
      cancelled = true;
    };
  }, [dataVersion, i18n.language]);

  // Closing the reconnect wizard bumps `dataVersion`. Re-probe so
  // rows that just got their credentials drop off the banner
  // without forcing the user to leave + re-enter the tab.
  useEffect(() => {
    if (dataVersion === 0) return;
    listAccountsMissingCredentials()
      .then((missing) =>
        setMissingIds(new Set(missing.map((acc) => acc.id))),
      )
      .catch((err) => {
        console.warn('list_accounts_missing_credentials failed', err);
      });
  }, [dataVersion]);

  /** Open the wizard with the subset of accounts that currently
   *  show as missing. Re-resolves against the live `accounts` /
   *  `missingIds` so a stale render can't accidentally hand the
   *  wizard a deleted row. */
  const openReconnectWizard = useCallback(() => {
    const targets = accounts.filter((acc) => missingIds.has(acc.id));
    if (targets.length === 0) return;
    openSyncAccountsConnect(targets);
  }, [accounts, missingIds, openSyncAccountsConnect]);

  /** What the sidebar shows of an account that came, went or has another name. One that
   *  holds no data has nothing but its own row there. */
  const showAgain = useCallback(
    (holdsData: boolean) => {
      refresh();
      void Promise.allSettled([
        refreshAccounts(),
        ...(holdsData ? [refreshCalendars(), refreshTaskLists(), refreshContactLists()] : []),
      ]);
    },
    [refresh, refreshAccounts, refreshCalendars, refreshTaskLists, refreshContactLists],
  );

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!open.form || submitting) return;
    setError(null);
    setSubmitting(true);
    const save = open.typed(displayName);
    const { said, stands, answer } = await actions.save(save, open.form.signs_in);
    setSubmitting(false);
    if (stands === 'nothing') {
      setError(said);
      return;
    }
    announce(said);
    setNotice(answer?.notice ?? null);
    if (open.reset()) setDisplayName('');
    showAgain(answer?.account?.holds_data !== false);
  };

  // Armed when the user triggers a delete from the listbox. The
  // post-refresh effect below sees the flag, moves focus back onto
  // the listbox so the user can keep arrow-navigating, then clears
  // it. Crucially the flag stays false on initial mount and on
  // create — those must not steal focus from whatever the caller
  // had focused (the Settings tab, the new-account form, …).
  const refocusListAfterReloadRef = useRef(false);

  const remove = useCallback(
    async (account: AccountRow) => {
      const asker = begin();
      if (asker === null) return;
      setError(null);
      const told = await actions.remove(account.id, asker);
      if (told === null) return;
      if (told.stands === 'nothing') {
        setError(told.said);
        return;
      }
      announce(told.said);
      refocusListAfterReloadRef.current = true;
      showAgain(true);
    },
    [actions, announce, begin, showAgain],
  );

  // Force a full cold re-sync of one external account: clears its delta tokens +
  // cached window across every container, then kicks a warm pass so each
  // re-bootstraps from the provider. The recovery path for a "stuck" external
  // cache — a bootstrap that enumerated an INCOMPLETE resource set yet persisted
  // a sync-token, so later deltas reported "no changes" over permanently-missing
  // events. Credentials are untouched, so there's no app-specific-password
  // re-entry (the whole reason we don't just tell the user to re-add the account).
  const [resyncing, setResyncing] = useState(false);
  const onResetSync = useCallback(
    async (acc: AccountRow) => {
      if (resyncing) return;
      setError(null);
      setResyncing(true);
      const { said, stands } = await actions.resync(acc.id);
      setResyncing(false);
      if (stands === 'nothing') setError(said);
      else announce(said);
    },
    [actions, announce, resyncing],
  );

  const headingId = useId();
  const optionId = (i: number) => `${headingId}-acc-${i}`;

  // Two-track focus model:
  //  - When the list has rows, the <ul> takes the tab stop and uses
  //    aria-activedescendant to spotlight the focused row. Arrow keys
  //    move the spotlight, Enter / Delete open the confirm dialog
  //    (no-op for the local row).
  //  - When the list is empty, the surrounding <section> takes the
  //    tab stop so the screen reader still hears the heading and the
  //    empty-state hint instead of skipping straight to the form.
  const sectionRef = useRef<HTMLElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  // Surface form-validation / backend errors to keyboard + SR users
  // by moving focus onto the alert region the moment it appears.
  // `role="alert"` already triggers an aria-live announcement on
  // its own, but NVDA's focus mode (which is what the rest of the
  // app uses) doesn't let the user navigate to prose without
  // dropping into browse mode. Focusing the region directly lets
  // them re-read it via Shift+arrow keys without a mode switch,
  // and gives sighted keyboard users a clear visual landing point.
  const errorRef = useRef<HTMLParagraphElement>(null);
  const [focusIndex, setFocusIndex] = useState(0);
  // The refresh-error details are focus stops that a background refetch
  // (60s poll / pass end) can UNMOUNT while they hold keyboard focus —
  // the errors just cleared. Focus would fall to <body>, outside the
  // application role, dropping NVDA out of focus mode with the dialog's
  // key handlers dead (the stranded-focus class of a3746ada). Catch the
  // drop after each error-set change and put focus back on the list.
  useEffect(() => {
    if (
      document.activeElement === document.body ||
      document.activeElement === null
    ) {
      listRef.current?.focus({ preventScroll: true });
    }
  }, [failures]);
  // Track whether the listbox currently owns DOM focus. Used to gate
  // `aria-activedescendant` so it only points at an option while the
  // listbox is actually focused. With the attribute set unconditionally
  // some screen readers (NVDA in particular) treat the listbox as the
  // current focus target the moment it enters the accessibility tree
  // and start reading the topmost option, even though keyboard focus
  // is still on the Settings tab. The gating turns that into a no-op.
  const [listHasFocus, setListHasFocus] = useState(false);
  // Inline rename (F2 on the focused row). `editingId` drives which
  // row renders an <input>; `editingRef` mirrors it synchronously so
  // commit-on-blur and the focus-return blur can't double-fire (state
  // updates are async, the ref is not).
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState('');
  const editingRef = useRef<{ id: string } | null>(null);
  const editInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (focusIndex >= accounts.length) {
      setFocusIndex(Math.max(0, accounts.length - 1));
    }
  }, [accounts.length, focusIndex]);

  // Focus + select the rename input when it appears.
  useEffect(() => {
    if (editingId) {
      editInputRef.current?.focus();
      editInputRef.current?.select();
    }
  }, [editingId]);

  // After a delete completes (refresh has finished, `loading` flipped
  // back to false) the row that was focused no longer exists — its
  // delete button got unmounted along with it, so the Modal's focus
  // restoration ends up at <body>. Pull focus back onto the listbox
  // so the user can keep arrow-navigating. On initial load and on
  // create we leave focus alone: the SettingsDialog tab keeps it on
  // entry, the form keeps it after add.
  useEffect(() => {
    if (loading) return;
    if (!refocusListAfterReloadRef.current) return;
    refocusListAfterReloadRef.current = false;
    (listRef.current ?? sectionRef.current)?.focus({ preventScroll: true });
  }, [loading, accounts.length]);

  // Pull focus to the error region whenever it transitions from
  // empty → set. See the `errorRef` comment for the rationale.
  // `preventScroll: true` keeps the dialog viewport stable when the
  // alert is already on screen. An open name field keeps it: leaving it
  // would close it, and the alert is read anyway.
  useEffect(() => {
    if (error && errorRef.current && !editingRef.current) {
      errorRef.current.focus({ preventScroll: true });
    }
  }, [error]);

  const tryDelete = useCallback(
    (i: number) => {
      const acc = accounts[i];
      if (!acc) return;
      if (!acc.offers.includes('remove')) {
        announce(t('dialogs.accounts.localCannotDelete'));
        return;
      }
      void remove(acc);
    },
    [accounts, announce, remove, t],
  );

  const startRename = (i: number) => {
    const acc = accounts[i];
    if (!acc) return;
    setFocusIndex(i);
    setEditDraft(acc.display_name);
    editingRef.current = { id: acc.id };
    setEditingId(acc.id);
  };

  // Close the inline editor; focus returns to the listbox. The ref guard makes the
  // focus-return blur a no-op.
  const closeRename = () => {
    editingRef.current = null;
    setEditingId(null);
    listRef.current?.focus({ preventScroll: true });
  };
  // Save what was typed, once: with Enter, or by leaving the field.
  const savingRename = useRef<{ id: string } | null>(null);
  const saveRename = async (byHand: boolean) => {
    const edit = editingRef.current;
    if (!edit || savingRename.current === edit) return;
    savingRename.current = edit;
    setError(null);
    const { said, stands } = await renameAccount(edit.id, editDraft);
    if (savingRename.current === edit) savingRename.current = null;
    // Meanwhile it may have been closed, and another be open.
    const isOpen = editingRef.current === edit;
    if (stands === 'nothing') {
      setError(said);
      // The field stays open to try again.
      if (!byHand && isOpen) closeRename();
      return;
    }
    if (isOpen) closeRename();
    if (said === '') return;
    announce(said);
    refresh();
    refreshAccounts();
  };

  const handleListKey = (e: React.KeyboardEvent<HTMLUListElement>) => {
    // While the inline editor is open the keydown bubbles up from the
    // <input>; ignore it here so Enter/Delete don't also fire delete.
    if (editingRef.current) return;
    if (e.key === 'F2') {
      e.preventDefault();
      startRename(focusIndex);
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (accounts.length === 0) return;
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        setFocusIndex((i) => Math.min(i + 1, accounts.length - 1));
        return;
      case 'ArrowUp':
        e.preventDefault();
        setFocusIndex((i) => Math.max(i - 1, 0));
        return;
      case 'Home':
        e.preventDefault();
        setFocusIndex(0);
        return;
      case 'End':
        e.preventDefault();
        setFocusIndex(accounts.length - 1);
        return;
      case 'Enter':
      case ' ':
      case 'Spacebar':
      case 'Delete':
      case 'Backspace':
        e.preventDefault();
        tryDelete(focusIndex);
        return;
      default:
        return;
    }
  };

  const sectionTabIndex = accounts.length === 0 && !loading ? 0 : -1;

  const chosen = accounts[focusIndex] as AccountRow | undefined;
  const offered = (offer: AccountRow['offers'][number]) => chosen?.offers.includes(offer) === true;
  const focusedFailure = failures.get(chosen?.id ?? '');
  // With its provider, or by its password or token.
  const signsInAgain = chosen?.repair?.how === 'sign_in';
  return (
    <>
      <div className="form">
        {/* The "Loading accounts …" / "5 accounts." live region we used
            to render here was useful when this panel lived in its own
            modal — opening the modal explicitly meant the user wanted
            that summary. Inside the Settings tab it just fires on
            every tab switch, drowning the user in count chatter they
            didn't ask for. The information stays reachable via the
            listbox semantics: NVDA already announces "1 of 5" when
            focus enters the list. Create / delete confirmations go
            through the global Announcer, so the events that actually
            matter still surface. */}

        {error && (
          <p
            ref={errorRef}
            role="alert"
            tabIndex={-1}
            className="form__error"
          >
            {error}
          </p>
        )}

        {/* §19.11 step 8 — banner for accounts whose credentials
            are missing on this device. Shown above the listbox so
            it lives in tab order before the rows and can be
            actioned without arrow-navigating into the list first.
            The "Connect" button opens the existing reconnect
            wizard with the matching subset. */}
        {missingIds.size > 0 && (
          <section
            aria-labelledby={`${headingId}-missing`}
            className="accounts-missing-banner"
            role="status"
          >
            <p id={`${headingId}-missing`} className="form__hint">
              {missingIds.size === 1
                ? t('dialogs.accounts.missingCredentials_one')
                : t('dialogs.accounts.missingCredentials_other', {
                    count: missingIds.size,
                  })}
            </p>
            <button
              type="button"
              className="form__action"
              onClick={openReconnectWizard}
            >
              {t('dialogs.accounts.missingCredentialsConnect')}
            </button>
          </section>
        )}

        <section
          ref={sectionRef}
          tabIndex={sectionTabIndex}
          aria-labelledby={`${headingId}-list`}
          aria-describedby={
            accounts.length === 0 ? `${headingId}-empty` : undefined
          }
          className="accounts-list-section"
        >
          <h3 id={`${headingId}-list`} className="form__label">
            {t('dialogs.accounts.existingHeading')}
          </h3>
          {accounts.length > 0 && (
            <p id={`${headingId}-hint`} className="form__hint">
              {t('dialogs.accounts.manageHint')}
            </p>
          )}
          {accounts.length === 0 && !loading ? (
            <p id={`${headingId}-empty`} className="form__hint">
              {t('dialogs.accounts.empty')}
            </p>
          ) : (
            <ul
              ref={listRef}
              role="listbox"
              tabIndex={0}
              aria-label={t('dialogs.accounts.listLabel')}
              aria-describedby={`${headingId}-hint`}
              aria-activedescendant={
                listHasFocus && accounts.length > 0
                  ? optionId(focusIndex)
                  : undefined
              }
              onFocus={() => setListHasFocus(true)}
              onBlur={() => setListHasFocus(false)}
              onKeyDown={handleListKey}
              className="accounts-list"
            >
              {accounts.map((acc, i) => {
                const isLocal = !acc.offers.includes('remove');
                const focused = i === focusIndex;
                const needsConnect = missingIds.has(acc.id);
                const failure = failures.get(acc.id);
                // §20.8 — the backend enriches each row with
                // a `plugin_loaded` flag. `false` here means
                // the adapter_kind maps to a plugin id that
                // isn't loaded (uninstalled, disabled, or
                // never installed on this device). Local
                // accounts ship with plugin_loaded=true even
                // though they're host-internal.
                const needsPlugin = acc.plugin_loaded === false;
                // Pick the row label template: local rows get the
                // special "can't be deleted" copy; remote rows
                // pick up the "needs credentials" variant when
                // the keychain probe came back empty, so SR users
                // hear the state as they arrow through. The
                // missing-plugin state takes precedence over the
                // missing-credentials state — without the plugin,
                // re-entering credentials wouldn't help.
                const rowLabelKey = isLocal
                  ? 'dialogs.accounts.rowLabelLocal'
                  : needsPlugin
                    ? 'dialogs.accounts.rowLabelMissingPlugin'
                    : needsConnect
                      ? 'dialogs.accounts.rowLabelMissing'
                      : 'dialogs.accounts.rowLabel';
                return (
                  <li
                    key={acc.id}
                    id={optionId(i)}
                    role="option"
                    // Only expose the selection state while the listbox
                    // is focused. With `aria-selected="true"` set on the
                    // first row from the moment the listbox enters the
                    // a11y tree, NVDA reads that row aloud on every tab
                    // switch — even though keyboard focus is still on
                    // the Settings tab. When the user actually tabs
                    // into the list, listHasFocus flips and the right
                    // row gets aria-selected back.
                    aria-selected={listHasFocus ? focused : undefined}
                    aria-label={
                      t(rowLabelKey, {
                        name: acc.display_name,
                        kind: acc.kind_name || acc.adapter_kind,
                      }) +
                      (failure === undefined
                        ? ''
                        : ` ${say(failure.row, t, i18n.language)}`)
                    }
                    className={
                      'accounts-list__item' +
                      (focused ? ' accounts-list__item--focused' : '') +
                      (needsConnect ? ' accounts-list__item--needs-connect' : '') +
                      (needsPlugin ? ' accounts-list__item--needs-plugin' : '')
                    }
                    onClick={() => {
                      // Ignore row clicks while inline-editing — the
                      // click bubbles from the rename <input>.
                      if (editingRef.current) return;
                      // A click only SELECTS the row (like arrowing to it).
                      // Deleting is a deliberate action — the Delete key (per
                      // the list hint) or the explicit "Delete account" button
                      // in the detail area below — never an accidental click.
                      setFocusIndex(i);
                    }}
                  >
                    {editingId === acc.id ? (
                      <input
                        ref={editInputRef}
                        type="text"
                        className="accounts-list__rename-input"
                        value={editDraft}
                        aria-label={t('dialogs.accounts.renameLabel', {
                          name: acc.display_name,
                        })}
                        onChange={(e) => setEditDraft(e.target.value)}
                        onClick={(e) => e.stopPropagation()}
                        onKeyDown={(e) => {
                          e.stopPropagation();
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            void saveRename(true);
                          } else if (e.key === 'Escape') {
                            e.preventDefault();
                            closeRename();
                          }
                        }}
                        onBlur={() => void saveRename(false)}
                      />
                    ) : (
                      <span className="accounts-list__name">
                        {acc.display_name}
                      </span>
                    )}
                    <span className="accounts-list__kind">
                      {acc.kind_name || acc.adapter_kind}
                    </span>
                    {needsPlugin && (
                      <span
                        className="accounts-list__badge accounts-list__badge--plugin"
                        aria-hidden="true"
                      >
                        {t('dialogs.accounts.missingPluginBadge')}
                      </span>
                    )}
                    {!needsPlugin && needsConnect && (
                      <span
                        className="accounts-list__badge"
                        aria-hidden="true"
                      >
                        {t('dialogs.accounts.missingBadge')}
                      </span>
                    )}
                    {failure !== undefined && (
                      <span
                        className="accounts-list__badge accounts-list__badge--refresh-error"
                        aria-hidden="true"
                      >
                        ⚠️ {t('dialogs.accounts.refreshErrors.badge')}
                      </span>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          {/* Refresh-error DETAILS for the focused account: which containers
              are failing, the provider's error text, and how stale the data
              the user currently sees is (last successful refresh). This panel
              lives inside the Settings Modal whose body is role="application"
              (NVDA stays in focus mode), so every line must be a FOCUS STOP —
              static markup would be invisible to NVDA here (see
              FocusableNote.tsx). Auth-shaped errors additionally get a real
              re-enter-password button: the reconnect wizard accepts any
              account, but its banner entry point only appears for MISSING
              credentials, so a present-but-wrong password needs this path. */}
          {focusedFailure !== undefined && (
            <section
              className="accounts-refresh-errors"
              aria-label={say(focusedFailure.heading, t, i18n.language)}
            >
              <h4 tabIndex={0} aria-label={say(focusedFailure.heading, t, i18n.language)}>
                {say(focusedFailure.heading, t, i18n.language)}
              </h4>
              {focusedFailure.cause === 'auth' && (
                <FocusableNote className="accounts-refresh-errors__auth-hint">
                  {t(
                    signsInAgain
                      ? 'dialogs.accounts.refreshErrors.authHintOauth'
                      : 'dialogs.accounts.refreshErrors.authHint',
                  )}
                </FocusableNote>
              )}
              {focusedFailure.note.length > 0 && (
                <FocusableNote>
                  {say(focusedFailure.note, t, i18n.language)}
                </FocusableNote>
              )}
              <ul>
                {focusedFailure.entries.map((entry) => {
                  const line = say(entry.said, t, i18n.language);
                  return (
                    <li key={entry.key} tabIndex={0} aria-label={line}>
                      {line}
                    </li>
                  );
                })}
              </ul>
              {focusedFailure.cause === 'auth' && chosen?.repair && (
                <button
                  type="button"
                  className="form__action accounts-refresh-errors__reconnect"
                  onClick={() => openSyncAccountsConnect([chosen], 'repair')}
                >
                  {t(
                    signsInAgain
                      ? 'dialogs.accounts.refreshErrors.signInAgain'
                      : 'dialogs.accounts.refreshErrors.reenterPassword',
                  )}
                </button>
              )}
            </section>
          )}
          {chosen && offered('edit') && (
            <button
              type="button"
              className="form__action accounts-list__edit"
              onClick={() => setEditingAccount(chosen)}
            >
              {t('dialogs.accounts.editAccount', { name: chosen.display_name })}
            </button>
          )}
          {/* Per-account recovery: force a full cold re-sync of the FOCUSED
              external account. Clears its delta tokens + cached window so the
              next refresh re-bootstraps the whole collection from the provider —
              fixes a "stuck" cache where a bootstrap cached an incomplete set as
              complete (events that exist on the device but never show here).
              Credentials are untouched (no re-auth). */}
          {chosen && offered('resync') && (
            <button
              type="button"
              className="form__action accounts-list__resync"
              onClick={() => void onResetSync(chosen)}
              aria-disabled={resyncing || undefined}
            >
              {resyncing
                ? t('dialogs.accounts.resyncing')
                : t('dialogs.accounts.forceResync', { name: chosen.display_name })}
            </button>
          )}
          {/* Explicit delete affordance for the focused external account — the
              pointer path now that a row click only selects. Keyboard users
              still delete via the Delete key (see the list hint). */}
          {chosen && offered('remove') && (
            <button
              type="button"
              className="form__action form__action--danger accounts-list__delete"
              onClick={() => tryDelete(focusIndex)}
            >
              {t('dialogs.accounts.deleteAccount', { name: chosen.display_name })}
            </button>
          )}
        </section>

        <section aria-labelledby={`${headingId}-add`} className="accounts-add-section">
          <h3 id={`${headingId}-add`} className="form__label">
            {t('dialogs.accounts.addHeading')}
          </h3>
          <form onSubmit={onSubmit} className="form">
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.accounts.kindLabel')}
              </span>
              <select
                value={kind}
                onChange={(e) => setKind(e.target.value as AdapterKind)}
              >
                {/* Whatever the host reported, named by the adapter that
                    owns the kind — including one Aperio has never heard of. */}
                {offeredKinds.map((entry) => (
                  <option key={entry.kind} value={entry.kind}>
                    {entry.name}
                  </option>
                ))}
              </select>
            </label>

            <label className="form__field">
              <span className="form__label">
                {t('dialogs.accounts.nameLabel')}
              </span>
              <input
                type="text"
                value={displayName}
                onChange={(e) => setDisplayName(e.target.value)}
                placeholder={t('dialogs.accounts.namePlaceholder')}
                autoComplete="off"
                required
              />
            </label>

            {open.form && (
              <AccountSchemaForm
                form={open.form}
                values={open.values}
                onChange={open.change}
              />
            )}
            {open.found && (
              <p
                role="status"
                aria-live="polite"
                className="form__hint accounts-test-ok"
              >
                {open.found}
              </p>
            )}

            <div className="form__actions">
              <AccountFormButtons open={open} busy={submitting} />
              <button
                type="submit"
                className="form__action form__action--primary"
                aria-disabled={submitting || !open.form || undefined}
              >
                {t('dialogs.accounts.add')}
              </button>
            </div>
          </form>
        </section>

      </div>

      {questionDialog}

      {editingAccount && (
        <AccountEditDialog
          account={editingAccount}
          onClose={() => setEditingAccount(null)}
          onSaved={() => showAgain(false)}
        />
      )}
      {notice && (
        <ContactsPrivacyNoticeModal
          notice={notice}
          onClose={() => {
            noticeRead();
            setNotice(null);
          }}
        />
      )}
    </>
  );
}
