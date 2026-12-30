import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  askedBetween,
  readErrorMessage,
  type AdapterKindInfo,
  type SyncPlaceChosen,
} from '@aperio/shared';

import { useAnnouncer } from '../../a11y/announcerContext';
import { FocusableNote } from '../../a11y/FocusableNote';
import { listAdapterKinds } from '../../api/client';
import { useAccountForm } from '../../state/useAccountForm';
import { useQuestions } from '../../state/useQuestions';
import { useSyncActions } from '../../state/useSyncActions';
import { AccountSchemaForm } from '../AccountSchemaForm';

/**
 * Where the dataset is to be kept, asked of a device that starts: it has no account yet to
 * choose. The fields are the ones of the adapter's own account form. Whether a dataset is
 * there already, and what is asked before this device joins it, is the core's
 * (`host_core::sync_actions`).
 */
export function SyncTargetSchemaForm({
  onConnected,
}: {
  /** This device syncs. Some accounts of a dataset it joined may still have to be signed in
   *  to. */
  onConnected: (chosen: SyncPlaceChosen) => void;
}) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const actions = useSyncActions();
  const { begin, questionDialog } = useQuestions();

  const [kinds, setKinds] = useState<AdapterKindInfo[]>([]);
  const [kind, setKind] = useState('');
  const [deviceName, setDeviceName] = useState('');
  const [passphrase, setPassphrase] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The error is about the passphrase. */
  const [isLocked, setIsLocked] = useState(false);
  const errorRef = useRef<HTMLParagraphElement>(null);
  const passphraseRef = useRef<HTMLInputElement>(null);
  const errorId = useId();

  // Landing on it reads it, each time, also where the same is refused again. What is wrong
  // with the passphrase is read with its field.
  const showError = useCallback((why: string, ofPassphrase = false) => {
    setError(why);
    setIsLocked(ofPassphrase);
    requestAnimationFrame(() => {
      (ofPassphrase ? passphraseRef : errorRef).current?.focus({ preventScroll: true });
    });
  }, []);
  const showRefused = useCallback(
    (why: string | null) => (why === null ? setError(null) : showError(why)),
    [showError],
  );

  useEffect(() => {
    let isGone = false;
    listAdapterKinds(language).then(
      (all) => {
        if (isGone) return;
        // Also the folder of this device, whose account is always there.
        const usable = all.filter((it) => it.can_sync && (it.offered || it.implicit));
        setKinds(usable);
        setKind((now) =>
          usable.some((it) => it.kind === now) ? now : (usable[0]?.kind ?? ''),
        );
      },
      (err: unknown) => {
        if (!isGone) showError(readErrorMessage(err, t));
      },
    );
    return () => {
      isGone = true;
    };
  }, [showError, language, t]);

  const { form, values, change } = useAccountForm({ kind }, showRefused);

  const connect = async () => {
    const asker = busy || !form ? null : begin();
    if (asker === null) return;
    setError(null);
    setIsLocked(false);
    setBusy(true);
    announce(t('dialogs.settings.sync.adapterConnecting'), 'polite');
    const told = await actions.choose(
      { at: 'new', adapter_kind: kind, values, device_name: deviceName },
      passphrase,
      askedBetween(asker, setBusy),
    );
    setBusy(false);
    if (told === null) return;
    const { said, stands, answer } = told;
    if (stands === 'nothing' || answer === null) {
      showError(said, answer?.asks_passphrase);
      return;
    }
    announce(said, 'assertive');
    onConnected(answer);
  };

  return (
    <div className="sync-target-form">
      <label className="form__field">
        <span className="form__label">{t('dialogs.settings.sync.adapterKind')}</span>
        <select
          value={kind}
          onChange={(e) => setKind(e.target.value)}
          disabled={kinds.length === 0}
        >
          {kinds.map((k) => (
            <option key={k.kind} value={k.kind}>
              {k.name}
            </option>
          ))}
        </select>
      </label>

      {form && <AccountSchemaForm form={form} values={values} onChange={change} />}

      <label className="form__field">
        <span className="form__label">{t('dialogs.settings.sync.deviceName')}</span>
        <input
          value={deviceName}
          onChange={(e) => setDeviceName(e.target.value)}
          autoComplete="off"
        />
      </label>

      <label className="form__field">
        <span className="form__label">
          {t('dialogs.settings.sync.adoptRemoteE2ePassphraseLabel')}
        </span>
        <input
          ref={passphraseRef}
          type="password"
          value={passphrase}
          onChange={(e) => setPassphrase(e.target.value)}
          autoComplete="current-password"
          aria-invalid={isLocked || undefined}
          aria-describedby={isLocked && error ? errorId : undefined}
        />
        <span className="form__hint">{t('dialogs.settings.sync.placePassphraseHint')}</span>
      </label>

      {error && (
        <FocusableNote
          id={errorId}
          ref={errorRef}
          className="sync-panel__error form__error"
        >
          {error}
        </FocusableNote>
      )}

      <div className="form__actions">
        <button
          type="button"
          aria-disabled={busy || !form}
          aria-busy={busy}
          onClick={() => void connect()}
        >
          {busy
            ? t('dialogs.settings.sync.adapterConnecting')
            : t('dialogs.settings.sync.targetConnect')}
        </button>
      </div>
      {questionDialog}
    </div>
  );
}
