import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import type { AccountTold } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import type { AccountRow } from '../api/types';
import { useAccountActions } from '../state/useAccountActions';
import { Modal } from './Modal';

/**
 * "Konten verbinden" wizard (DESIGN.md §19.11 step 8).
 *
 * After a successful `accept_remote_dataset_values` on a fresh device,
 * the snapshot has populated the `accounts` table — but the OS
 * keychain on this device is empty, so every external adapter is
 * unreachable until the user re-attaches credentials. Secrets are
 * device-local by design (§19.2.1) and intentionally never
 * traverse the sync store.
 *
 * The dialog renders one row per missing account. The row says how it is put right
 * (`AccountRow.repair`, the word of its adapter): by typing its password or token
 * again, or by a sign-in in the browser, which holds the button until the answer is
 * back.
 *
 * Per-row success removes the row from the list. When the list
 * empties the dialog closes itself (the user is done). The
 * "Later" button at the bottom closes the dialog without
 * touching pending rows — the next sync round will surface the
 * affected accounts as `auth` failures so the user has a path
 * back to this same wizard via the Settings panel.
 */
export interface SyncAccountsConnectDialogProps {
  isOpen: boolean;
  onClose: () => void;
  /** Which story the intro tells. 'restore' (default): §19.11 —
   *  accounts came from the sync store and their credentials are
   *  missing on this device. 'repair': the credentials exist but the
   *  provider rejects them (refresh-error surface) — the restore copy
   *  would be factually wrong for that user. */
  reason?: 'restore' | 'repair';
  /** Pre-fetched list of accounts the dialog should walk. The
   *  caller (SyncPanel) reads this from
   *  `listAccountsMissingCredentials` so the wizard only opens
   *  when there's actually something to do. */
  accounts: AccountRow[];
}

type RowStatus =
  | { kind: 'idle' }
  | { kind: 'busy' }
  | { kind: 'error'; message: string };

export function SyncAccountsConnectDialog({
  isOpen,
  onClose,
  accounts: initialAccounts,
  reason = 'restore',
}: SyncAccountsConnectDialogProps) {
  const { t } = useTranslation();
  const actions = useAccountActions();
  const announce = useAnnouncer();
  // Local working copy: rows disappear from the list once their
  // reconnect succeeds. Seeded from the prop on mount; subsequent
  // updates to the prop are ignored — the wizard is a snapshot of
  // the state when it was opened, not a live view.
  const [pending, setPending] = useState<AccountRow[]>(initialAccounts);
  const [rowStatus, setRowStatus] = useState<Record<string, RowStatus>>({});
  // Per-row password input state. Keyed by account id so each
  // row keeps its own value while the user types.
  const [passwordInputs, setPasswordInputs] = useState<Record<string, string>>(
    {},
  );

  // Re-seed when the dialog opens with a new account list — the
  // caller passes a fresh array each time, so a referential
  // comparison is enough to detect "fresh open".
  useEffect(() => {
    setPending(initialAccounts);
    setRowStatus({});
    setPasswordInputs({});
  }, [initialAccounts]);

  // Close automatically once the user has worked through every
  // row. The empty-list check after the initial open is the
  // canonical "wizard done" signal.
  useEffect(() => {
    if (isOpen && pending.length === 0) {
      // Defer the close so the success announcement reaches the
      // live region before the dialog unmounts.
      const handle = window.setTimeout(() => {
        onClose();
      }, 50);
      return () => window.clearTimeout(handle);
    }
    return undefined;
  }, [isOpen, onClose, pending.length]);

  // Resolving a row unmounts the Save/Sign-in button that was holding focus,
  // which drops focus to <body> — out of #app-root's role="application", so
  // NVDA leaves application mode and Escape/Tab go dead. Repark focus onto the
  // still-mounted list container so focus stays inside the dialog and the next
  // pending account is one Tab away. When the LAST row resolves the <ul> is
  // gone (replaced by the "done" note) so listRef is null and this is a
  // harmless no-op — the auto-close effect + Modal's restore take over. The rAF
  // runs after the removal commits (so listRef reflects the shrunk list) and
  // before Modal's last-resort recovery frame, so this informed repark wins.
  const listRef = useRef<HTMLUListElement>(null);
  const reparkFocus = useCallback(() => {
    requestAnimationFrame(() => listRef.current?.focus({ preventScroll: true }));
  }, []);

  const setStatus = useCallback((accountId: string, status: RowStatus) => {
    setRowStatus((prev) => ({ ...prev, [accountId]: status }));
  }, []);

  const removeRow = useCallback(
    (accountId: string) => {
      setPending((prev) => prev.filter((row) => row.id !== accountId));
      setRowStatus((prev) => {
        const next = { ...prev };
        delete next[accountId];
        return next;
      });
      setPasswordInputs((prev) => {
        const next = { ...prev };
        delete next[accountId];
        return next;
      });
      reparkFocus();
    },
    [reparkFocus],
  );

  // Rows whose sign-in needs the client secret of a registration of their own typed first:
  // on a second device, where that is only on the one that first connected the account. The
  // host says so, the row grows a field, and the next sign-in takes it along.
  const [secretNeeded, setSecretNeeded] = useState<Record<string, boolean>>({});

  const repair = async (account: AccountRow, doing: () => Promise<AccountTold>) => {
    setStatus(account.id, { kind: 'busy' });
    const { said, stands, answer } = await doing();
    if (stands === 'nothing') {
      if (answer?.needs_client_secret) {
        setSecretNeeded((prev) => ({ ...prev, [account.id]: true }));
      }
      setStatus(account.id, { kind: 'error', message: said });
      return;
    }
    announce(said);
    removeRow(account.id);
  };
  const typed = (account: AccountRow) => passwordInputs[account.id] ?? '';

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('syncAccountsConnect.title')}
      className="sync-accounts-connect"
      // The wizard is dismissible — "Later" is a legitimate
      // choice — but the backdrop tap is too easy to hit when
      // the dialog is doing real work. Force the conscious
      // gesture via the explicit close button.
      dismissOnBackdrop={false}
    >
      <FocusableNote className="sync-accounts-connect__body">
        {t(
          reason === 'repair'
            ? 'syncAccountsConnect.bodyRepair'
            : 'syncAccountsConnect.body',
        )}
      </FocusableNote>
      <FocusableNote className="sync-accounts-connect__hint">
        {t(
          reason === 'repair'
            ? 'syncAccountsConnect.hintRepair'
            : 'syncAccountsConnect.hint',
        )}
      </FocusableNote>
      {pending.length === 0 ? (
        <FocusableNote className="sync-accounts-connect__empty">
          {t('syncAccountsConnect.empty')}
        </FocusableNote>
      ) : (
        <ul
          ref={listRef}
          tabIndex={-1}
          aria-label={t('syncAccountsConnect.listLabel')}
          className="sync-accounts-connect__list"
        >
          {pending.map((account) => (
            <SyncAccountsConnectRow
              key={account.id}
              account={account}
              status={rowStatus[account.id] ?? { kind: 'idle' }}
              password={typed(account)}
              onPasswordChange={(value) =>
                setPasswordInputs((prev) => ({
                  ...prev,
                  [account.id]: value,
                }))
              }
              onSavePassword={() =>
                void repair(account, () => actions.enterSecret(account.id, typed(account)))
              }
              onSignIn={() =>
                void repair(account, () =>
                  actions.signInAgain(account.id, typed(account).trim() || null),
                )
              }
              kindLabel={
                account.kind_short_name || account.kind_name || account.adapter_kind
              }
              needsClientSecret={secretNeeded[account.id] === true}
            />
          ))}
        </ul>
      )}
      <div className="sync-accounts-connect__actions">
        <button type="button" onClick={onClose}>
          {pending.length === 0
            ? t('syncAccountsConnect.actionDone')
            : t('syncAccountsConnect.actionLater')}
        </button>
      </div>
    </Modal>
  );
}

interface RowProps {
  account: AccountRow;
  status: RowStatus;
  password: string;
  onPasswordChange: (value: string) => void;
  onSavePassword: () => void;
  onSignIn: () => void;
  /** The device is missing the bring-your-own OAuth client secret, so the
   *  sign-in needs it typed first. Set from the host's own refusal, never
   *  guessed here. */
  needsClientSecret: boolean;
  /** What the adapter that owns this kind calls itself, in its compact form.
   *  Resolved by the parent from the host's answer — this row holds no table of
   *  provider names, and neither does the app. */
  kindLabel: string;
}

function SyncAccountsConnectRow({
  account,
  kindLabel,
  status,
  password,
  onPasswordChange,
  onSavePassword,
  onSignIn,
  needsClientSecret,
}: RowProps) {
  const { t } = useTranslation();
  const inputId = useId();
  const isBusy = status.kind === 'busy';

  const { repair } = account;

  return (
    <li className="sync-accounts-connect__row">
      <div className="sync-accounts-connect__row-head">
        <strong className="sync-accounts-connect__row-name">
          {account.display_name}
        </strong>
        <span className="sync-accounts-connect__row-kind">{kindLabel}</span>
      </div>
      {repair?.how === 'sign_in' && (
        <div className="sync-accounts-connect__row-action">
          <p className="sync-accounts-connect__row-hint">
            {t('syncAccountsConnect.oauthHint')}
          </p>
          {needsClientSecret && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.accounts.clientSecretLabel')}
              </span>
              <input
                type="password"
                value={password}
                onChange={(e) => onPasswordChange(e.target.value)}
                autoComplete="off"
              />
              <span className="form__hint">
                {t('syncAccountsConnect.clientSecretHint')}
              </span>
            </label>
          )}
          <button
            type="button"
            // aria-disabled, not native `disabled`: the OAuth round-trip opens
            // the system browser and blocks for a long time; natively disabling
            // the focused button would drop focus to <body> for that whole
            // window, pulling NVDA out of the dialog. Keep it focusable and
            // block re-entry in the handler.
            aria-disabled={isBusy}
            aria-busy={isBusy}
            onClick={() => {
              if (!isBusy) onSignIn();
            }}
          >
            {isBusy
              ? t('syncAccountsConnect.signingIn')
              : t('syncAccountsConnect.actionSignIn')}
          </button>
        </div>
      )}
      {repair?.how === 'enter' && (
        <div className="sync-accounts-connect__row-action">
          <label htmlFor={inputId}>{repair.label}</label>
          <input
            id={inputId}
            type="password"
            value={password}
            onChange={(e) => onPasswordChange(e.target.value)}
            autoComplete="new-password"
            disabled={isBusy}
          />
          <button
            type="button"
            // aria-disabled keeps focus on Save through the save round-trip
            // (native `disabled` would blur to <body>). The empty-password gate
            // rides the same flag; the handler re-checks both conditions.
            aria-disabled={isBusy || password.trim().length === 0}
            aria-busy={isBusy}
            onClick={() => {
              if (!isBusy && password.trim().length > 0) onSavePassword();
            }}
          >
            {isBusy
              ? t('syncAccountsConnect.saving')
              : t('syncAccountsConnect.actionSave')}
          </button>
        </div>
      )}
      {status.kind === 'error' && (
        <p className="sync-accounts-connect__row-error" role="alert">
          {status.message}
        </p>
      )}
    </li>
  );
}
