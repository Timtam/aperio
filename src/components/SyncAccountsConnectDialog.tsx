import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import { isProviderBusy, readErrorMessage } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  isCommandError,
  listAdapterKinds,
  reconnectAccount,
  refreshAccountCache,
  setAccountSecret,
} from '../api/client';
import type { Account, AdapterKind } from '../api/types';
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
 * The dialog renders one row per missing account. The row form
 * branches on `adapter_kind`:
 *   - **password-based** (CalDAV, iCal-with-auth, EWS, Vikunja,
 *     Todoist): inline password input + "Save" → `setAccountSecret`.
 *     The single-slot model is enough for these — the dialog
 *     reuses the per-kind label ("API token" / "password") so the
 *     placeholder copy stays accurate.
 *   - **OAuth** (Google, Microsoft Graph): a single "Sign in"
 *     button → `reconnectAccount`.
 *     Both commands open the system browser and block until the
 *     callback round-trips.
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
  accounts: Account[];
}

type RowStatus =
  | { kind: 'idle' }
  | { kind: 'busy' }
  | { kind: 'error'; message: string };

/** Which adapters sign in through a provider — asked of the host, which reads
 *  it off each adapter's declared schema, rather than named here. An adapter
 *  that signs in cannot be repaired with a pasted password, so this decides
 *  which of the two affordances a row offers. */
function useOAuthKinds(lang: string): {
  kinds: Set<AdapterKind>;
  ready: boolean;
} {
  const [state, setState] = useState<{
    kinds: Set<AdapterKind>;
    ready: boolean;
  }>({ kinds: new Set(), ready: false });
  useEffect(() => {
    let cancelled = false;
    void listAdapterKinds(lang)
      .then((list) => {
        if (cancelled) return;
        setState({
          kinds: new Set(
            list.filter((k) => k.declares_oauth).map((k) => k.kind),
          ),
          ready: true,
        });
      })
      // A failure leaves `ready` false, so the rows stay unrendered rather than
      // offering a password field to an account that cannot take one.
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
    // Re-fetched when the language changes: each adapter names its own kinds,
    // so the answer is in whatever language it was asked for.
  }, [lang]);
  return state;
}

export function SyncAccountsConnectDialog({
  isOpen,
  onClose,
  accounts: initialAccounts,
  reason = 'restore',
}: SyncAccountsConnectDialogProps) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  // Local working copy: rows disappear from the list once their
  // reconnect succeeds. Seeded from the prop on mount; subsequent
  // updates to the prop are ignored — the wizard is a snapshot of
  // the state when it was opened, not a live view.
  const [pending, setPending] = useState<Account[]>(initialAccounts);
  const [rowStatus, setRowStatus] = useState<Record<string, RowStatus>>({});
  // Which of these accounts sign in through a provider. Until the host answers,
  // the rows are not rendered at all: a row drawn on the assumption "not OAuth"
  // offers a password field, and a password typed into it for a Google account
  // is a wasted attempt that ends in an error message.
  const { kinds: oauthKinds, ready: kindsReady } = useOAuthKinds(i18n.language);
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

  // Translate a thrown error from the backend reconnect commands
  // into a short user-visible message. A code we don't recognise
  // reads as the host said it, so the user has something to act on
  // rather than a generic "failed".
  const messageForError = useCallback(
    (err: unknown): string => {
      // A busy provider says so before any code does (decision 273).
      if (isProviderBusy(err)) return readErrorMessage(err, t);
      if (isCommandError(err)) {
        switch (err.code) {
          case 'auth':
            return t('syncAccountsConnect.errorAuth');
          case 'network':
            return t('syncAccountsConnect.errorNetwork');
          case 'invalid_input':
            return t('syncAccountsConnect.errorInvalidInput');
        }
      }
      return readErrorMessage(err, t);
    },
    [t],
  );

  const onSavePassword = useCallback(
    async (account: Account) => {
      const secret = (passwordInputs[account.id] ?? '').trim();
      if (!secret) {
        setStatus(account.id, {
          kind: 'error',
          message: t('syncAccountsConnect.errorEmpty'),
        });
        return;
      }
      setStatus(account.id, { kind: 'busy' });
      try {
        await setAccountSecret(account.id, secret);
        announce(
          t('syncAccountsConnect.connectedAnnouncement', {
            name: account.display_name,
          }),
        );
        removeRow(account.id);
        // Retry the failing containers right away: storing the secret alone
        // never contacts the provider, so without this kick the refresh-error
        // warning would outlive a successful repair until the next scheduled
        // pass — and a still-wrong password would look identical to success.
        void refreshAccountCache(account.id).catch(() => undefined);
      } catch (err) {
        // eslint-disable-next-line no-console
        console.warn('set_account_secret failed', err);
        setStatus(account.id, {
          kind: 'error',
          message: messageForError(err),
        });
      }
    },
    [announce, messageForError, passwordInputs, removeRow, setStatus, t],
  );

  // Rows whose sign-in needs the bring-your-own client secret typed first —
  // a SECOND device, where the secret lives only on the machine that first
  // connected the account. The backend answers `client_secret_required`, the
  // row grows a field, and the retry passes it along.
  const [secretNeeded, setSecretNeeded] = useState<Record<string, boolean>>({});

  const onOAuthSignIn = useCallback(
    async (account: Account) => {
      setStatus(account.id, { kind: 'busy' });
      try {
        const secret = (passwordInputs[account.id] ?? '').trim();
        await reconnectAccount(account.id, secret || undefined);
        announce(
          t('syncAccountsConnect.connectedAnnouncement', {
            name: account.display_name,
          }),
        );
        removeRow(account.id);
        // Same rationale as the password path: retry now so the error
        // surface reflects the repair (or its failure) promptly.
        void refreshAccountCache(account.id).catch(() => undefined);
      } catch (err) {
        // eslint-disable-next-line no-console
        console.warn('reconnect_oauth_account failed', err);
        if (isCommandError(err) && err.code === 'client_secret_required') {
          setSecretNeeded((prev) => ({ ...prev, [account.id]: true }));
          setStatus(account.id, {
            kind: 'error',
            message: t('syncAccountsConnect.clientSecretNeeded'),
          });
          return;
        }
        setStatus(account.id, {
          kind: 'error',
          message: messageForError(err),
        });
      }
    },
    [announce, messageForError, passwordInputs, removeRow, setStatus, t],
  );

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
      {!kindsReady ? null : pending.length === 0 ? (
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
              password={passwordInputs[account.id] ?? ''}
              onPasswordChange={(value) =>
                setPasswordInputs((prev) => ({
                  ...prev,
                  [account.id]: value,
                }))
              }
              onSavePassword={() => void onSavePassword(account)}
              onOAuthSignIn={() => void onOAuthSignIn(account)}
              isOAuth={oauthKinds.has(account.adapter_kind)}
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
  account: Account;
  status: RowStatus;
  password: string;
  onPasswordChange: (value: string) => void;
  onSavePassword: () => void;
  onOAuthSignIn: () => void;
  /** Whether this account signs in through its provider, decided by the host
   *  from the adapter's declaration rather than by this component. */
  isOAuth: boolean;
  /** The device is missing the bring-your-own OAuth client secret, so the
   *  sign-in needs it typed first. Set from the backend's own refusal — never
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
  onOAuthSignIn,
  needsClientSecret,
  isOAuth,
}: RowProps) {
  const { t } = useTranslation();
  const inputId = useId();
  const isBusy = status.kind === 'busy';

  const secretLabel = useMemo(() => {
    // Token vs password is purely a UI distinction; both go to
    // the same backend command. Picking the right label keeps the
    // copy honest — "password" for an API token would mislead.
    switch (account.adapter_kind) {
      case 'vikunja':
      case 'todoist':
        return t('syncAccountsConnect.secretLabelToken');
      default:
        return t('syncAccountsConnect.secretLabelPassword');
    }
  }, [account.adapter_kind, t]);

  return (
    <li className="sync-accounts-connect__row">
      <div className="sync-accounts-connect__row-head">
        <strong className="sync-accounts-connect__row-name">
          {account.display_name}
        </strong>
        <span className="sync-accounts-connect__row-kind">{kindLabel}</span>
      </div>
      {isOAuth ? (
        <div className="sync-accounts-connect__row-action">
          <p className="sync-accounts-connect__row-hint">
            {t('syncAccountsConnect.oauthHint')}
          </p>
          {needsClientSecret && (
            <label className="form__field">
              <span className="form__label">
                {t('syncAccountsConnect.clientSecretLabel')}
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
              if (!isBusy) onOAuthSignIn();
            }}
          >
            {isBusy
              ? t('syncAccountsConnect.signingIn')
              : t('syncAccountsConnect.actionSignIn')}
          </button>
        </div>
      ) : (
        <div className="sync-accounts-connect__row-action">
          <label htmlFor={inputId}>{secretLabel}</label>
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
