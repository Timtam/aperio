import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  askedBetween,
  asksIfNeeded,
  say,
  type Asker,
  type Became,
  type Message,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { useDateFormat } from '../intl/dateFormat';
import { useDialogState } from '../state/dialogStateContext';
import { useGoToSettingsTab } from '../state/useGoToSettingsTab';
import { useQuestions } from '../state/useQuestions';
import { useSyncPage, useSyncRound, useSyncStanding } from '../state/useSync';
import { useSyncActions } from '../state/useSyncActions';
import { SyncProtocolSection } from './SyncProtocolSection';
import { SyncDevicesPanel } from './sync/SyncDevicesPanel';
import { SyncTargetAccountPicker } from './sync/SyncTargetAccountPicker';

/** What changes the dataset. */
type Work = 'compact' | 'passphrase' | 'disable' | 'enable' | 'adopt';

/**
 * Settings → Synchronisation (DESIGN-core-frontends.md §3.39): how the sync stands, which
 * account holds the dataset, the devices on it, its encryption, and the log of the rounds.
 * The core asks, writes and words all of it (`host_core::sync_actions`).
 *
 * A place is not described here: a dataset is kept at an account, and those are added under
 * Settings → Accounts. Only a device that starts describes one
 * ([`SyncTargetSchemaForm`](./sync/SyncTargetSchemaForm.tsx)).
 */
export function SyncPanel() {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const fmt = useDateFormat();
  const { openSyncConflicts } = useDialogState();
  const goToGeneral = useGoToSettingsTab('general');
  const status = useSyncStanding();
  const { page, loadError, readAgain } = useSyncPage();
  const { lastReport, failure, triggering, triggerSync } = useSyncRound();
  const actions = useSyncActions();
  const { begin, questionDialog } = useQuestions();
  const words = (message: Message) => say(message, t, i18n.language);
  const lastFailure = words(status?.failure ?? []);

  const stateHeadingId = useId();
  const adapterHeadingId = useId();
  const intervalHeadingId = useId();
  const protocolHeadingId = useId();
  const passphraseHeadingId = useId();
  const enableE2eHeadingId = useId();
  const devicesHeadingId = useId();

  const [oldPassphrase, setOldPassphrase] = useState('');
  const [newPassphrase, setNewPassphrase] = useState('');
  const [firstPassphrase, setFirstPassphrase] = useState('');
  const [itsPassphrase, setItsPassphrase] = useState('');

  // What was typed for a change has gone in with it.
  const typedFor: Partial<Record<Work, ((text: string) => void)[]>> = {
    passphrase: [setOldPassphrase, setNewPassphrase],
    disable: [setOldPassphrase, setNewPassphrase],
    enable: [setFirstPassphrase],
    adopt: [setItsPassphrase],
  };

  // One change of the dataset at a time: each waits for a round that runs, which may take
  // minutes.
  const [working, setWorking] = useState<Work | null>(null);
  // What became of the last one, where its button is.
  const [became, setBecame] = useState<{ of: Work; said: string; failed: boolean } | null>(null);
  const change = async (work: Work, doing: (asker: Asker) => Promise<Became | null>) => {
    if (working !== null) return;
    // Most of them ask nothing, and may take minutes: what does ask is not kept from it.
    const asker = asksIfNeeded(begin);
    setBecame(null);
    setWorking(work);
    const told = await doing(askedBetween(asker, (is) => setWorking(is ? work : null)));
    setWorking(null);
    if (told === null) return;
    const failed = told.stands === 'nothing';
    setBecame({ of: work, said: told.said, failed });
    announce(told.said, failed ? 'assertive' : 'polite');
    if (!failed) typedFor[work]?.forEach((clear) => clear(''));
  };
  const becameOf = (work: Work) =>
    became?.of === work && (
      <FocusableNote
        className={became.failed ? 'sync-panel__error form__error' : 'sync-panel__hint'}
      >
        {became.said}
      </FocusableNote>
    );
  /** `aria-disabled` rather than `disabled` for every button here: one that is disabled while
   *  it works loses the focus, and with it the way back into the dialog. */
  const changing = (work: Work, label: string, running: string, onPress: () => void) => (
    <button
      type="button"
      aria-disabled={!status?.configured || working !== null}
      aria-busy={working === work}
      onClick={() => {
        if (status?.configured && working === null) onPress();
      }}
    >
      {t(`dialogs.settings.sync.${working === work ? running : label}`)}
    </button>
  );

  // Switching the encryption swaps the section below, and the button that did it goes with
  // the old one. The focus it held lands on the line that says how it is now.
  const encryptionNoteRef = useRef<HTMLParagraphElement>(null);
  const encrypted = status?.e2e_enabled;
  const wasEncrypted = useRef(encrypted);
  useEffect(() => {
    const before = wasEncrypted.current;
    wasEncrypted.current = encrypted;
    if (before === undefined || encrypted === undefined || before === encrypted) return;
    if (document.activeElement === document.body) encryptionNoteRef.current?.focus();
  }, [encrypted]);

  const onTargetChanged = useCallback(async () => {
    // What went wrong at one target says nothing of the next.
    setBecame(null);
    await readAgain();
  }, [readAgain]);

  const [disconnecting, setDisconnecting] = useState(false);
  const [disconnectError, setDisconnectError] = useState<string | null>(null);
  const onDisconnect = async () => {
    const asker = disconnecting ? null : begin();
    if (asker === null) return;
    setDisconnectError(null);
    const told = await actions.disconnect(askedBetween(asker, setDisconnecting));
    if (told !== null && told.stands === 'nothing') {
      setDisconnectError(told.said);
      announce(told.said, 'assertive');
    } else if (told !== null) {
      // What was typed was the passphrase of that dataset.
      Object.values(typedFor).flat().forEach((clear) => clear(''));
      // The button goes with the target. The picker lands the focus on its status, which
      // says that this device syncs through no account: that is what came of it.
      await onTargetChanged();
    }
    setDisconnecting(false);
  };

  const lastSyncedLabel = status?.last_synced_at
    ? t('dialogs.settings.sync.stateLastSynced', {
        time: fmt.format(new Date(status.last_synced_at), 'PPPp'),
      })
    : t('dialogs.settings.sync.stateNeverSynced');
  /** What this device syncs through, once that is known. */
  const at = page !== null && status?.configured ? page.current : null;
  const isKnown = page !== null || loadError !== null;
  const isRunning = triggering || status?.in_flight === true;
  const mayRun = status?.configured === true && !isRunning;

  return (
    <div className="sync-panel">
      <section aria-labelledby={stateHeadingId}>
        <h3 id={stateHeadingId}>{t('dialogs.settings.sync.stateTitle')}</h3>
        {page && <FocusableNote className="sync-panel__hint">{words(page.state)}</FocusableNote>}
        {status?.configured && (
          <>
            <FocusableNote className="sync-panel__hint" ref={encryptionNoteRef}>
              {status.e2e_enabled
                ? t('dialogs.settings.sync.e2eActive')
                : t('dialogs.settings.sync.e2eInactive')}
            </FocusableNote>
            {/* The encryption is gone, but something failed after that: the section it was
                asked for in is gone too. */}
            {!status.e2e_enabled && became?.failed && becameOf('disable')}
            <FocusableNote className="sync-panel__hint">
              {status.e2e_enabled
                ? t('dialogs.settings.sync.credentialsSyncedNote')
                : t('dialogs.settings.sync.credentialsLocalNote')}
            </FocusableNote>
          </>
        )}
        <FocusableNote className="sync-panel__hint">{lastSyncedLabel}</FocusableNote>
        {lastReport && (
          <FocusableNote className="sync-panel__hint">
            {t('dialogs.settings.sync.lastReport', {
              pushed: lastReport.pushed_logs,
              fetched: lastReport.fetched_logs,
              applied: lastReport.applied,
            })}
          </FocusableNote>
        )}
        {/* The host says it (`useSyncNews`). */}
        {(failure ?? lastFailure) && (
          <FocusableNote className="sync-panel__error form__error">
            {`${t('dialogs.settings.sync.errorPrefix')}: ${failure ?? lastFailure}`}
          </FocusableNote>
        )}
        {status?.last_error_code === 'auth' && (
          <p className="sync-panel__warning" role="status">
            {t('dialogs.settings.sync.authFailureBanner')}
          </p>
        )}
        {status?.sustained_failure && (
          <p className="sync-panel__warning" role="status">
            {t('dialogs.settings.sync.sustainedFailureBanner')}
          </p>
        )}
        {becameOf('compact')}
        <div className="sync-panel__actions">
          <button
            type="button"
            aria-disabled={!mayRun}
            aria-busy={isRunning}
            onClick={() => {
              if (mayRun) void triggerSync();
            }}
          >
            {isRunning
              ? t('dialogs.settings.sync.syncing')
              : t('dialogs.settings.sync.syncNow')}
          </button>
          {changing('compact', 'compactNow', 'compacting', () =>
            void change('compact', () => actions.compact()),
          )}
          {status != null && status.conflicts > 0 && (
            <button type="button" onClick={openSyncConflicts}>
              {t('syncStatus.conflict', { count: status.conflicts })}
            </button>
          )}
        </div>
      </section>

      <section aria-labelledby={intervalHeadingId}>
        <h3 id={intervalHeadingId}>
          {t('dialogs.settings.general.refreshIntervalLabel')}
        </h3>
        {/* How often this device syncs is the one refresh interval, under Allgemein (Toni,
            2026-11-09), with or without a sync target. */}
        <FocusableNote className="sync-panel__hint">
          {t('dialogs.settings.sync.intervalMoved')}
        </FocusableNote>
        <button type="button" onClick={goToGeneral}>
          {t('dialogs.settings.openGeneral')}
        </button>
      </section>

      <section aria-labelledby={adapterHeadingId}>
        <h3 id={adapterHeadingId}>{t('dialogs.settings.sync.targetTitle')}</h3>
        {/* Also where nothing syncs through it: it has to be possible to let go of it. */}
        {page?.through && (
          <div className="sync-panel__connected-summary">
            <FocusableNote className="sync-panel__hint">{words(page.through)}</FocusableNote>
            {disconnectError && (
              <FocusableNote className="sync-panel__error form__error">
                {disconnectError}
              </FocusableNote>
            )}
            <div className="sync-panel__actions">
              <button
                type="button"
                aria-disabled={disconnecting}
                aria-busy={disconnecting}
                onClick={() => void onDisconnect()}
              >
                {t('dialogs.settings.sync.adapterDisconnect')}
              </button>
            </div>
          </div>
        )}
        <SyncTargetAccountPicker page={page} loadError={loadError} onChanged={onTargetChanged} />
      </section>

      {/* What this device is called belongs to it and outlives a change of target; who takes
          part belongs to the dataset. */}
      <section aria-labelledby={devicesHeadingId}>
        <h3 id={devicesHeadingId}>{t('dialogs.settings.sync.devicesTitle')}</h3>
        <SyncDevicesPanel at={isKnown ? at : undefined} />
      </section>

      {/* Another device encrypted the dataset. */}
      {status?.configured &&
        !status.e2e_enabled &&
        status.last_error_code === 'encryption_required' && (
          <section className="sync-panel__remote-e2e-banner">
            {/* Without what came of it below, which is announced. */}
            <div role="alert">
              <h3>{t('dialogs.settings.sync.adoptRemoteE2eTitle')}</h3>
              <FocusableNote>{t('dialogs.settings.sync.adoptRemoteE2eHint')}</FocusableNote>
            </div>
            <Passphrase
              label={t('dialogs.settings.sync.adoptRemoteE2ePassphraseLabel')}
              value={itsPassphrase}
              onChange={setItsPassphrase}
            />
            {becameOf('adopt')}
            <div className="sync-panel__actions">
              {changing('adopt', 'adoptRemoteE2eAction', 'adoptRemoteE2eRunning', () =>
                void change('adopt', () => actions.goAlong(itsPassphrase)),
              )}
            </div>
          </section>
        )}

      {status?.configured && !status.e2e_enabled && (
        <section aria-labelledby={enableE2eHeadingId}>
          <h3 id={enableE2eHeadingId}>{t('dialogs.settings.sync.enableE2eTitle')}</h3>
          <FocusableNote className="sync-panel__hint">
            {t('dialogs.settings.sync.enableE2eHint')}
          </FocusableNote>
          <FocusableNote className="sync-panel__hint sync-panel__hint--warning">
            {t('dialogs.settings.sync.enableE2eMultiDeviceWarning')}
          </FocusableNote>
          <Passphrase
            label={t('dialogs.settings.sync.enableE2ePassphraseLabel')}
            value={firstPassphrase}
            onChange={setFirstPassphrase}
            isNew
          />
          {becameOf('enable')}
          <div className="sync-panel__actions">
            {changing('enable', 'enableE2eAction', 'enableE2eRunning', () =>
              void change('enable', (asker) => actions.encrypt(firstPassphrase, asker)),
            )}
          </div>
        </section>
      )}

      {status?.configured && status.e2e_enabled && (
        <section aria-labelledby={passphraseHeadingId}>
          <h3 id={passphraseHeadingId}>
            {t('dialogs.settings.sync.passphraseChangeTitle')}
          </h3>
          <FocusableNote className="sync-panel__hint">
            {t('dialogs.settings.sync.passphraseChangeHint')}
          </FocusableNote>
          <Passphrase
            label={t('dialogs.settings.sync.passphraseChangeOld')}
            value={oldPassphrase}
            onChange={setOldPassphrase}
          />
          <Passphrase
            label={t('dialogs.settings.sync.passphraseChangeNew')}
            value={newPassphrase}
            onChange={setNewPassphrase}
            isNew
          />
          {becameOf('passphrase')}
          {becameOf('disable')}
          <div className="sync-panel__actions">
            {changing('passphrase', 'passphraseChangeAction', 'passphraseChangeRunning', () =>
              void change('passphrase', () =>
                actions.changePassphrase(oldPassphrase, newPassphrase),
              ),
            )}
            {changing('disable', 'disableE2eAction', 'disableE2eRunning', () =>
              void change('disable', (asker) => actions.decrypt(oldPassphrase, asker)),
            )}
          </div>
          <FocusableNote className="sync-panel__hint">
            {t('dialogs.settings.sync.disableE2eHint')}
          </FocusableNote>
        </section>
      )}

      <SyncProtocolSection headingId={protocolHeadingId} />
      {questionDialog}
    </div>
  );
}

function Passphrase({
  label,
  value,
  onChange,
  isNew = false,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  isNew?: boolean;
}) {
  return (
    <div className="sync-panel__field">
      <label>
        {label}
        <input
          type="password"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          autoComplete={isNew ? 'new-password' : 'current-password'}
        />
      </label>
    </div>
  );
}
