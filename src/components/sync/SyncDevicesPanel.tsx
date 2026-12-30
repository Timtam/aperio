import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  askedBetween,
  hostCall,
  readErrorMessage,
  say,
  type Message,
  type SyncDeviceRow,
  type SyncDevices,
} from '@aperio/shared';

import { useAnnouncer } from '../../a11y/announcerContext';
import { FocusableNote } from '../../a11y/FocusableNote';
import { syncDeviceName } from '../../api/client';
import { useQuestions } from '../../state/useQuestions';
import { useSyncActions } from '../../state/useSyncActions';
import { SettingsSelectorDetail, type SettingsSelectorGroup } from '../SettingsSelectorDetail';

/** Module scope so the memos inside the shared selector stay stable. */
const deviceId = (device: SyncDeviceRow): string => device.id;

export interface SyncDevicesPanelProps {
  /** The account this device syncs through, `null` for none; missing until it is known. */
  at: string | null | undefined;
}

/**
 * Settings → Synchronisation, the devices: what this one is called, and who takes part.
 *
 * The name belongs to this device and outlives a change of target. The list is the
 * dataset's: a device somebody no longer uses keeps it from being compacted, so it can be
 * taken off. One that still runs puts itself back.
 *
 * What there is to know of a device stands in its line of the list, so that an arrow key
 * compares two of them. Its whole id is behind the button: nobody looks for it while going
 * through the list. After one was taken off the focus lands on the status, as its line and
 * button are gone.
 */
export function SyncDevicesPanel({ at }: SyncDevicesPanelProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const actions = useSyncActions();
  const { begin, questionDialog } = useQuestions();
  const words = useCallback((message: Message) => say(message, t, language), [t, language]);

  const [name, setName] = useState('');
  const [savedName, setSavedName] = useState('');
  /** What the system calls this device, offered and never written by itself. */
  const [suggested, setSuggested] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);

  /** `null` until they are read. */
  const [read, setRead] = useState<SyncDevices | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const statusRef = useRef<HTMLParagraphElement>(null);
  const errorRef = useRef<HTMLParagraphElement>(null);

  // Each time, also where the same is refused again. Landing on it reads it.
  const showError = (why: string) => {
    setError(why);
    requestAnimationFrame(() => errorRef.current?.focus({ preventScroll: true }));
  };

  useEffect(() => {
    syncDeviceName().then(
      ({ configured, suggested: offered }) => {
        setName(configured ?? '');
        setSavedName(configured ?? '');
        setSuggested(offered);
      },
      (err: unknown) => console.warn('reading the device name failed', err),
    );
  }, []);

  // Only the last read counts: the one of the target before may take longer.
  const reads = useRef(0);
  const readDevices = useCallback(async () => {
    const its = ++reads.current;
    try {
      const devices = await hostCall('sync_devices');
      if (its !== reads.current) return;
      setRead(devices);
      setLoadError(null);
    } catch (err) {
      if (its !== reads.current) return;
      setRead(null);
      setLoadError(readErrorMessage(err, t));
    }
  }, [t]);
  useEffect(() => {
    if (at !== undefined) void readDevices();
  }, [at, readDevices]);

  const isChanged = name.trim() !== savedName;
  const saveName = async () => {
    if (isSaving || !isChanged) return;
    setIsSaving(true);
    setError(null);
    const told = await actions.nameDevice(name);
    if (told.stands === 'nothing') {
      showError(told.said);
    } else {
      setSavedName(name.trim());
      announce(told.said);
      // Its own line is called by it.
      await readDevices();
    }
    setIsSaving(false);
  };

  const forget = async (device: SyncDeviceRow) => {
    const asker = busyId === null ? begin() : null;
    if (asker === null) return;
    setError(null);
    const told = await actions.forgetDevice(
      device.id,
      words(device.name),
      askedBetween(asker, (is) => setBusyId(is ? device.id : null)),
    );
    if (told !== null && told.stands === 'nothing') {
      showError(told.said);
    } else if (told !== null) {
      await readDevices();
      announce(told.said);
      requestAnimationFrame(() => statusRef.current?.focus({ preventScroll: true }));
    }
    setBusyId(null);
  };

  const groups: SettingsSelectorGroup<SyncDeviceRow>[] = useMemo(() => {
    const items = read?.devices ?? [];
    const label = t('dialogs.settings.sync.devicesGroupLabel');
    return items.length === 0 ? [] : [{ id: 'devices', label, items }];
  }, [read, t]);

  const detail = (device: SyncDeviceRow) => (
    <>
      {/* Not to land on: its line in the list just said it. */}
      {device.facts.map((fact, index) => (
        <p key={index} className="sync-panel__hint">
          {words([fact])}
        </p>
      ))}
      {!device.is_this_device && (
        <div className="sync-panel__actions">
          <button
            type="button"
            aria-disabled={busyId !== null}
            aria-busy={busyId === device.id}
            onClick={() => {
              if (busyId === null) void forget(device);
            }}
          >
            {t(
              busyId === device.id
                ? 'dialogs.settings.sync.deviceForgetting'
                : 'dialogs.settings.sync.deviceForget',
              { name: words(device.name) },
            )}
          </button>
        </div>
      )}
      <FocusableNote className="sync-panel__hint">{words(device.known_as)}</FocusableNote>
    </>
  );

  const status = read ? words(read.status) : t('dialogs.accounts.loading');
  return (
    <div className="sync-panel__devices">
      <label className="form__field">
        <span className="form__label">{t('dialogs.settings.sync.deviceName')}</span>
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={suggested ?? ''}
          autoComplete="off"
        />
      </label>
      <FocusableNote className="sync-panel__hint">
        {t('dialogs.settings.sync.deviceNameHint')}
      </FocusableNote>
      <div className="sync-panel__actions">
        <button
          type="button"
          // Not `disabled`, which would drop the focus while it works.
          aria-disabled={isSaving || !isChanged}
          aria-busy={isSaving}
          onClick={() => void saveName()}
        >
          {t('dialogs.settings.sync.deviceNameSave')}
        </button>
        {suggested && !name.trim() && (
          <button type="button" onClick={() => setName(suggested)}>
            {t('dialogs.settings.sync.deviceNameUseSuggested', { name: suggested })}
          </button>
        )}
      </div>

      {error && (
        <FocusableNote ref={errorRef} className="sync-panel__error form__error">
          {error}
        </FocusableNote>
      )}

      <FocusableNote
        ref={statusRef}
        className={
          read?.failed || loadError ? 'sync-panel__error form__error' : 'sync-panel__hint'
        }
      >
        {loadError
          ? t('dialogs.settings.sync.devicesLoadFailed', { message: loadError })
          : status}
      </FocusableNote>
      <FocusableNote className="sync-panel__hint">
        {t('dialogs.settings.sync.devicesIntro')}
      </FocusableNote>

      {groups.length > 0 && (
        <SettingsSelectorDetail<SyncDeviceRow>
          groups={groups}
          getItemId={deviceId}
          getItemName={(device) => words(device.name)}
          getItemSummary={(device) => words(device.facts)}
          selectorLabel={t('dialogs.settings.sync.devicesSelectorLabel')}
          optionLabel={({ name: called, summary }) =>
            t('dialogs.settings.sync.deviceOptionLabel', { name: called, summary })
          }
          detailHeading={({ name: called }) =>
            t('dialogs.settings.sync.deviceDetailHeading', { name: called })
          }
          // Below the panel's own heading, an <h3>.
          detailHeadingLevel={4}
          renderDetail={detail}
        />
      )}
      {questionDialog}
    </div>
  );
}
