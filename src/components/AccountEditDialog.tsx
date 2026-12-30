import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import type { AccountRow } from '../api/types';
import { useAccountActions } from '../state/useAccountActions';
import { useAccountForm } from '../state/useAccountForm';
import { AccountFormButtons } from './AccountFormButtons';
import { AccountSchemaForm } from './AccountSchemaForm';
import { Modal } from './Modal';

/**
 * Change an account that is there: its name, its address, its password. The form is the one
 * the add flow draws, filled in by the core with what is stored; a password field stays
 * empty, and left so it keeps what there is.
 *
 * Saving travels: the other devices take the settings and, encrypted, the password.
 */
export function AccountEditDialog({
  onClose,
  account,
  onSaved,
}: {
  onClose: () => void;
  account: AccountRow;
  /** Called after a successful save (the panel reloads its list). */
  onSaved: () => void;
}) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const actions = useAccountActions();
  const [displayName, setDisplayName] = useState(account.display_name);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const open = useAccountForm({ id: account.id }, setError);

  // The dialog is an application: a sentence that has no focus cannot be read again.
  const errorRef = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (error) errorRef.current?.focus({ preventScroll: true });
  }, [error]);

  const onSubmit = async () => {
    if (!open.form || busy) return;
    setError(null);
    setBusy(true);
    const { said, stands } = await actions.save(open.typed(displayName), open.form.signs_in);
    setBusy(false);
    if (stands === 'nothing') {
      setError(said);
      return;
    }
    announce(said);
    onSaved();
    onClose();
  };

  return (
    <Modal
      isOpen
      onClose={onClose}
      title={t('dialogs.accounts.editTitle', { name: account.display_name })}
    >
      <form
        className="form"
        onSubmit={(e) => {
          e.preventDefault();
          void onSubmit();
        }}
      >
        {error && (
          <p ref={errorRef} className="form__error" role="alert" tabIndex={-1}>
            {error}
          </p>
        )}
        <label className="form__field">
          <span className="form__label">{t('dialogs.accounts.nameLabel')}</span>
          <input
            type="text"
            value={displayName}
            onChange={(e) => setDisplayName(e.target.value)}
            autoComplete="off"
            required
          />
        </label>
        {open.form ? (
          <AccountSchemaForm form={open.form} values={open.values} onChange={open.change} />
        ) : error == null ? (
          <p className="form__hint">{t('views.loading')}</p>
        ) : null}
        {open.found && (
          <p className="form__hint" role="status">
            {open.found}
          </p>
        )}
        <div className="form__actions">
          <AccountFormButtons open={open} busy={busy} />
          <button
            type="submit"
            className="form__action"
            aria-disabled={busy || !open.form || undefined}
          >
            {busy ? t('dialogs.accounts.editSaving') : t('dialogs.save')}
          </button>
          <button type="button" className="form__action" onClick={onClose}>
            {t('dialogs.confirm.cancel')}
          </button>
        </div>
      </form>
    </Modal>
  );
}
