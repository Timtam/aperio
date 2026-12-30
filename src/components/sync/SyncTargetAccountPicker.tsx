import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  askedBetween,
  say,
  type Message,
  type SyncPage,
  type SyncPlaceRow,
} from '@aperio/shared';

import { useAnnouncer } from '../../a11y/announcerContext';
import { FocusableNote } from '../../a11y/FocusableNote';
import { useGoToSettingsTab } from '../../state/useGoToSettingsTab';
import { useQuestions } from '../../state/useQuestions';
import { useSyncActions } from '../../state/useSyncActions';
import { SettingsSelectorDetail, type SettingsSelectorGroup } from '../SettingsSelectorDetail';

export interface SyncTargetAccountPickerProps {
  /** `null` until it is read, and where it cannot be. */
  page: SyncPage | null;
  /** Why it cannot. */
  loadError: string | null;
  /** This device syncs through another account, or no longer trusts a server. Through once
   *  the page shows it. */
  onChanged: () => Promise<void>;
}

/** Module scope so the memos inside the shared selector stay stable. */
const placeId = (place: SyncPlaceRow): string => place.account_id;
const placeName = (place: SyncPlaceRow): string => place.name;

/**
 * Settings → Synchronisation: which of your accounts holds the dataset. What is said here,
 * and what is asked before one is chosen (another server than the one confirmed, a dataset
 * that is already there), is the core's.
 *
 * Two lines carry the focus where a button goes: the status, which says through what this
 * device syncs, once that has changed; and the refusal, which is read by landing on it and is
 * therefore not announced as well.
 */
export function SyncTargetAccountPicker({
  page,
  loadError,
  onChanged,
}: SyncTargetAccountPickerProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const goToAccounts = useGoToSettingsTab('accounts');
  const actions = useSyncActions();
  const { begin, questionDialog } = useQuestions();
  const words = useCallback((message: Message) => say(message, t, language), [t, language]);

  /** The account at work. Never two at once: the choice follows the focus, and the button of
   *  the next one is a key away. */
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The account whose dataset needs a passphrase to be opened. */
  const [lockedId, setLockedId] = useState<string | null>(null);
  const [passphrase, setPassphrase] = useState('');
  const statusRef = useRef<HTMLParagraphElement>(null);
  const errorRef = useRef<HTMLParagraphElement>(null);

  const landOn = (ref: typeof statusRef) => {
    requestAnimationFrame(() => ref.current?.focus({ preventScroll: true }));
  };
  // Each time, also where the same is refused again.
  const showError = (why: string) => {
    setError(why);
    landOn(errorRef);
  };

  // Once nothing is chosen any more, the button that ended it is gone, and the status says
  // what came of it.
  const current = page?.current;
  const hadOne = useRef(false);
  useEffect(() => {
    if (current === undefined) return;
    if (hadOne.current && current === null) landOn(statusRef);
    hadOne.current = current !== null;
  }, [current]);

  const choose = async (place: SyncPlaceRow, opens: string) => {
    const asker = busyId === null ? begin() : null;
    if (asker === null) return;
    const { account_id: id, choose: button } = place;
    setError(null);
    setBusyId(id);
    // The button says it as well, but the one that has the focus is not read again.
    if (button) announce(words(button.busy_label), 'polite');
    const told = await actions.choose(
      { at: 'account', account_id: id },
      opens,
      askedBetween(asker, (is) => setBusyId(is ? id : null)),
    );
    if (told !== null && told.stands === 'nothing') {
      // It stays where the passphrase just typed does not open it either.
      setLockedId(told.answer?.asks_passphrase ? id : null);
      setPassphrase('');
      showError(told.said);
    } else if (told !== null) {
      setLockedId(null);
      setPassphrase('');
      await onChanged();
      announce(told.said);
      landOn(statusRef);
    }
    setBusyId(null);
  };

  const forgetServer = async (place: SyncPlaceRow) => {
    const asker = busyId === null ? begin() : null;
    if (asker === null) return;
    setError(null);
    const told = await actions.forgetServer(place.account_id, asker);
    if (told === null) return;
    if (told.stands === 'nothing') {
      showError(told.said);
      return;
    }
    await onChanged();
    announce(told.said);
    landOn(statusRef);
  };

  // A refusal belongs to the account it was for.
  const onSelectionChange = useCallback(() => {
    setError(null);
    setLockedId(null);
    setPassphrase('');
  }, []);

  const groups: SettingsSelectorGroup<SyncPlaceRow>[] = useMemo(
    () =>
      (page?.groups ?? []).map(({ adapter_kind: id, name: label, places: items }) => ({
        id,
        label,
        items,
      })),
    [page],
  );
  const isBusy = busyId !== null;

  const detail = (place: SyncPlaceRow) => {
    const { account_id: id, name, choose: button, fingerprint } = place;
    const mayOpen = !isBusy && passphrase.trim() !== '';
    return (
      <>
        <FocusableNote className="sync-panel__hint">{words(place.note)}</FocusableNote>
        {button && (
          <div className="sync-panel__actions">
            <button
              type="button"
              // Not `disabled`, which would drop the focus while it works.
              aria-disabled={isBusy}
              aria-busy={busyId === id}
              onClick={() => {
                if (!isBusy) void choose(place, '');
              }}
            >
              {words(busyId === id ? button.busy_label : button.label)}
            </button>
          </div>
        )}
        {lockedId === id && (
          <div className="sync-panel__field">
            <label>
              {t('dialogs.settings.sync.targetKeyPassphraseLabel')}
              <input
                type="password"
                value={passphrase}
                onChange={(e) => setPassphrase(e.target.value)}
                autoComplete="current-password"
              />
            </label>
            <div className="sync-panel__actions">
              <button
                type="button"
                aria-disabled={!mayOpen}
                aria-busy={busyId === id}
                onClick={() => {
                  if (mayOpen) void choose(place, passphrase);
                }}
              >
                {t('dialogs.settings.sync.targetKeyPassphraseUse', { name })}
              </button>
            </div>
          </div>
        )}
        {fingerprint && (
          <div className="sync-panel__field">
            <FocusableNote className="sync-panel__hint">{words(fingerprint)}</FocusableNote>
            <FocusableNote className="sync-panel__hint">
              {t('dialogs.settings.sync.sftpPinHint')}
            </FocusableNote>
            <div className="sync-panel__actions">
              <button
                type="button"
                aria-disabled={isBusy}
                onClick={() => {
                  if (!isBusy) void forgetServer(place);
                }}
              >
                {t('dialogs.settings.sync.sftpForgetPin')}
              </button>
            </div>
          </div>
        )}
      </>
    );
  };

  return (
    <div className="sync-panel__target">
      {page && (
        <FocusableNote ref={statusRef} className="sync-panel__hint">
          {words(page.status)}
        </FocusableNote>
      )}
      <FocusableNote className="sync-panel__hint">
        {t('dialogs.settings.sync.targetIntro')}
      </FocusableNote>

      {error && (
        <FocusableNote ref={errorRef} className="sync-panel__error form__error">
          {error}
        </FocusableNote>
      )}

      {loadError ? (
        <FocusableNote className="sync-panel__error form__error">
          {t('dialogs.settings.sync.targetLoadFailed', { message: loadError })}
        </FocusableNote>
      ) : page === null ? (
        <FocusableNote className="sync-panel__hint">
          {t('dialogs.accounts.loading')}
        </FocusableNote>
      ) : groups.length === 0 ? (
        <FocusableNote className="sync-panel__hint">
          {t('dialogs.settings.sync.targetEmpty')}
        </FocusableNote>
      ) : (
        <SettingsSelectorDetail<SyncPlaceRow>
          groups={groups}
          getItemId={placeId}
          getItemName={placeName}
          getItemSummary={(place) => words(place.summary)}
          selectorLabel={t('dialogs.settings.sync.targetSelectorLabel')}
          optionLabel={({ account: kind, name, summary }) =>
            t('dialogs.settings.sync.targetOptionLabel', { name, kind, summary })
          }
          detailHeading={({ account: kind, name }) =>
            t('dialogs.settings.sync.targetDetailHeading', { name, kind })
          }
          // Below the panel's own heading, an <h3>.
          detailHeadingLevel={4}
          // It opens on the account the status speaks of.
          preferredItemId={page.current}
          onSelectionChange={onSelectionChange}
          renderDetail={detail}
        />
      )}

      <div className="sync-panel__actions">
        <button type="button" onClick={goToAccounts}>
          {t('dialogs.settings.sync.targetAddAccount')}
        </button>
      </div>
      {questionDialog}
    </div>
  );
}
