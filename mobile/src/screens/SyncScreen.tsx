import { useFocusEffect, useNavigation } from '@react-navigation/native';
import { useCallback, useRef, useState, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInstance,
} from 'react-native';

import {
  askedBetween,
  asksIfNeeded,
  onHostEvent,
  readSyncStanding,
  roundFailedSaid,
  say,
  syncStanding,
  writeFailedSaid,
  type Asker,
  type Became,
  type CacheRefreshStatus,
  type Message,
  type Stands,
} from '@aperio/shared';
import { landSoonOn } from '../a11y/landOn';
import { sayAfterFocusMove, sayAfterFocusMoveEverywhere, showSaid } from '../a11y/said';
import { listAccounts } from '../api/accounts';
import { cacheRefreshStatus, refreshExternalCache, syncNow } from '../api/sync';
import { FormScrollView } from '../components/FormScrollView';
import { SyncDevicesPanel } from '../components/sync/SyncDevicesPanel';
import { SyncProtocolSection } from '../components/sync/SyncProtocolSection';
import { SyncTargetAccountPicker } from '../components/sync/SyncTargetAccountPicker';
import { formatLongDateTime } from '../intl/dateFormat';
import { beginQuestions } from '../state/askQuestion';
import { useRefreshFailures } from '../state/useRefreshFailures';
import { useSyncActions } from '../state/useSyncActions';
import { useSyncPage } from '../state/useSyncPage';
import { useSyncStanding } from '../state/useSyncStanding';
import { useThemedStyles, type ThemeColors } from '../theme';

const announce = (message: string) => AccessibilityInfo.announceForAccessibility(message);

type Work = 'compact' | 'disconnect' | 'resume' | 'passphrase' | 'disable' | 'enable' | 'adopt';

/**
 * Settings → Sync (DESIGN-core-frontends.md §3.39): how the sync stands, which account holds
 * the dataset, the devices on it, its encryption, and the log of the rounds. The core asks,
 * writes and words all of it (`host_core::sync_actions`); the desktop's twin is
 * `src/components/SyncPanel.tsx`. What the accounts themselves brought is shown here as well.
 */
export default function SyncScreen() {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const navigation = useNavigation();
  const styles = useThemedStyles(makeStyles);
  const status = useSyncStanding();
  const { page, loadError, readAgain } = useSyncPage();
  const actions = useSyncActions();
  const words = (message: Message) => say(message, t, language);

  const [cacheStatus, setCacheStatus] = useState<CacheRefreshStatus | null>(null);
  const [hasExternalAccounts, setHasExternalAccounts] = useState(false);
  // Which accounts cannot be read, and what of them.
  const failures = useRefreshFailures();

  const [firstPassphrase, setFirstPassphrase] = useState('');
  const [itsPassphrase, setItsPassphrase] = useState('');
  const [oldPassphrase, setOldPassphrase] = useState('');
  const [newPassphrase, setNewPassphrase] = useState('');

  const statusLineRef = useRef<TextInstance>(null);
  const encryptionLineRef = useRef<TextInstance>(null);
  const adoptBannerRef = useRef<TextInstance>(null);

  // One change at a time: it waits for a round that runs, which may take minutes. While
  // something is asked, nothing is on its way.
  const [working, setWorking] = useState<Work | null>(null);
  /** The round asked for here. */
  const [isSyncing, setIsSyncing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // What was typed for a change has gone in with it; what was typed for a dataset goes with
  // the dataset.
  const typedFor: Partial<Record<Work, ((text: string) => void)[]>> = {
    disconnect: [setFirstPassphrase, setItsPassphrase, setOldPassphrase, setNewPassphrase],
    passphrase: [setOldPassphrase, setNewPassphrase],
    disable: [setOldPassphrase, setNewPassphrase],
    enable: [setFirstPassphrase],
    adopt: [setItsPassphrase],
  };

  /**
   * One change, said once it is through. `goes` names the line for the cursor where the
   * button it was asked for with has gone. Its new text is read first, and what came
   * of it is said after that, or the read-out would cut it off.
   */
  const change = async (
    work: Work,
    doing: (asker: Asker) => Promise<Became | null>,
    goes: (stands: Stands) => RefObject<TextInstance | null> | null = () => null,
  ) => {
    if (working !== null) return;
    // Most of them ask nothing, and may take minutes: nobody else in the app is kept from
    // asking by that.
    const asker = asksIfNeeded(() => beginQuestions(t, language));
    setError(null);
    setWorking(work);
    const told = await doing(askedBetween(asker, (is) => setWorking(is ? work : null)));
    if (told !== null) {
      await Promise.all([readSyncStanding().catch(() => {}), readAgain()]);
    }
    setWorking(null);
    if (told === null) return;
    const { said, stands } = told;
    const line = navigation.isFocused() ? goes(stands) : null;
    if (line !== null) landSoonOn(line);
    if (stands === 'nothing') {
      // TalkBack reads the line of the error in any case.
      if (line === null) showSaid(setError, said);
      else {
        setError(said);
        sayAfterFocusMove(said);
      }
      return;
    }
    if (line === null) announce(said);
    else sayAfterFocusMoveEverywhere(said);
    typedFor[work]?.forEach((clear) => clear(''));
  };
  const goneOnceDone = (stands: Stands) => (stands === 'nothing' ? null : statusLineRef);
  // Switching the encryption swaps its section, also where something fails after that.
  const changeEncryption = (
    work: Work,
    doing: (asker: Asker) => Promise<Became | null>,
  ) => {
    const was = status?.e2e_enabled;
    return change(work, doing, () =>
      syncStanding()?.e2e_enabled === was ? null : encryptionLineRef,
    );
  };

  // The cursor goes to the banner that asks for the passphrase where somebody opened this
  // screen, or asked for the round that met it. A round nobody asked for leaves it alone.
  const landOnAdoptBanner = useCallback(() => {
    if (syncStanding()?.last_error_code !== 'encryption_required') return;
    if (navigation.isFocused()) landSoonOn(adoptBannerRef);
  }, [navigation]);
  useFocusEffect(
    useCallback(() => {
      readSyncStanding().then(landOnAdoptBanner, (err: unknown) =>
        console.warn('how the sync stands cannot be read', err),
      );
      cacheRefreshStatus().then(setCacheStatus, () => setCacheStatus(null));
      listAccounts().then(
        (accounts) => setHasExternalAccounts(accounts.some((a) => a.adapter_kind !== 'local')),
        () => {},
      );
    }, [landOnAdoptBanner]),
  );
  // How a pass over the accounts goes, while this is in front.
  useFocusEffect(useCallback(() => onHostEvent('cache_refresh', setCacheStatus), []));

  // What went wrong at one target says nothing of the next.
  const onTargetChanged = useCallback(async () => {
    setError(null);
    await Promise.all([readSyncStanding().catch(() => {}), readAgain()]);
  }, [readAgain]);

  const refreshCache = () => {
    refreshExternalCache().catch((err: unknown) =>
      showSaid(setError, writeFailedSaid(err, t)),
    );
  };

  const runSync = async () => {
    if (isSyncing) return;
    setError(null);
    setIsSyncing(true);
    announce(t('mobile.syncing'));
    try {
      const report = await syncNow();
      // What somebody has to decide, or at least to know, the host says (`useSyncNews`),
      // and this would cut it off.
      if (syncStanding()?.needs_you) return;
      announce(
        t('mobile.syncDone', {
          applied: report.applied,
          pushed: report.pushed_logs,
          fetched: report.fetched_logs,
        }),
      );
    } catch (err) {
      // The host says it.
      setError(roundFailedSaid(err, t));
      landOnAdoptBanner();
    } finally {
      setIsSyncing(false);
    }
  };

  const lastSynced =
    status?.last_synced_at != null
      ? t('dialogs.settings.sync.stateLastSynced', {
          time: formatLongDateTime(new Date(status.last_synced_at), language),
        })
      : t('dialogs.settings.sync.stateNeverSynced');
  /** What this device syncs through, once that is known. */
  const at = page !== null && status?.configured ? page.current : null;
  const isKnown = page !== null || loadError !== null;

  const cacheStatusLine = cacheStatus?.refreshing
    ? t('cacheRefresh.refreshing')
    : cacheStatus?.last_refreshed_at != null
      ? t('cacheRefresh.lastUpdated', {
          time: formatLongDateTime(new Date(cacheStatus.last_refreshed_at), language),
        })
      : t('cacheRefresh.never');

  const button = (
    label: string,
    onPress: () => void,
    {
      work,
      running,
      isMain = false,
    }: { work: Work | 'round'; running?: string; isMain?: boolean },
  ) => {
    const isRunning = work === 'round' ? isSyncing : working === work;
    const isOff = work === 'round' ? isSyncing : working !== null;
    const text = isRunning && running ? running : label;
    return (
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ disabled: isOff, busy: isRunning }}
        accessibilityLabel={text}
        disabled={isOff}
        onPress={onPress}
        style={({ pressed }) =>
          isMain
            ? [
                styles.primaryButton,
                pressed && styles.primaryPressed,
                isOff && styles.primaryDisabled,
              ]
            : [styles.ghostButton, pressed && styles.pressed]
        }
      >
        <Text style={isMain ? styles.primaryButtonText : styles.ghostButtonText}>{text}</Text>
      </Pressable>
    );
  };
  const passphrase = (label: string, value: string, onChangeText: (to: string) => void) => (
    <>
      <Text style={styles.label} aria-hidden>
        {label}
      </Text>
      <TextInput
        style={styles.input}
        value={value}
        onChangeText={onChangeText}
        accessibilityLabel={label}
        secureTextEntry
        autoCapitalize="none"
        autoCorrect={false}
      />
    </>
  );
  const of = (key: string) => t(`dialogs.settings.sync.${key}`);

  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      {/* No live region: the time in it is another with every round. */}
      <Text ref={statusLineRef} style={styles.status} accessibilityRole="text">
        {page
          ? `${words(page.state)} ${lastSynced}`
          : loadError === null
            ? t('mobile.loading')
            : lastSynced}
      </Text>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {/* Also where nothing syncs through it: it has to be possible to let go of it. */}
      {page?.through && (
        <View style={styles.field}>
          <Text style={styles.label} accessibilityRole="text">
            {words(page.through)}
          </Text>
          {button(
            of('adapterDisconnect'),
            () => void change('disconnect', actions.disconnect, goneOnceDone),
            { work: 'disconnect' },
          )}
        </View>
      )}

      {status?.configured && status?.sustained_failure === true && (
        <Text style={styles.warning} accessibilityRole="text">
          {t('mobile.syncSustainedFailure')}
        </Text>
      )}

      {/* §19.9 — the dataset was written by a newer Aperio; this build can't apply it. */}
      {status?.schema_too_old === true && (
        <View style={styles.field}>
          <Text style={styles.label} accessibilityRole="header">
            {t('syncStatus.schemaTooOld')}
          </Text>
          {/* The host says it as it is met. */}
          <Text style={styles.warning} accessibilityRole="text">
            {status.min_app_version_required != null
              ? `${t('syncStatus.announceSchemaTooOld')} (${status.min_app_version_required})`
              : t('syncStatus.announceSchemaTooOld')}
          </Text>
        </View>
      )}

      {/* §19.10 — this device was away for too long. */}
      {status?.stale_device_since != null && (
        <View style={styles.field}>
          <Text style={styles.label} accessibilityRole="header">
            {t('syncStaleResume.title')}
          </Text>
          <Text style={styles.hint} accessibilityRole="text">
            {t('syncStaleResume.mergeHint')}
          </Text>
          {button(
            t('syncStaleResume.actionContinue'),
            () => void change('resume', actions.resume, goneOnceDone),
            { work: 'resume', running: t('syncStaleResume.applying'), isMain: true },
          )}
        </View>
      )}

      {/* Why the last round failed, whoever asked for it. */}
      {status != null && status.failure.length > 0 && !error && (
        <Text style={styles.error} accessibilityRole="text">
          {of('errorPrefix')}: {words(status.failure)}
        </Text>
      )}

      {/* Another device encrypted the dataset. */}
      {status?.last_error_code === 'encryption_required' && (
        <View style={styles.field}>
          <Text ref={adoptBannerRef} style={styles.label} accessibilityRole="header">
            {of('adoptRemoteE2eTitle')}
          </Text>
          <Text style={styles.hint} accessibilityRole="text">
            {of('adoptRemoteE2eHint')}
          </Text>
          {passphrase(of('adoptRemoteE2ePassphraseLabel'), itsPassphrase, setItsPassphrase)}
          {button(
            of('adoptRemoteE2eAction'),
            () => void changeEncryption('adopt', () => actions.goAlong(itsPassphrase)),
            { work: 'adopt', running: of('adoptRemoteE2eRunning'), isMain: true },
          )}
        </View>
      )}

      {status?.configured &&
        button(t('mobile.syncNow'), () => void runSync(), {
          work: 'round',
          running: t('mobile.syncing'),
          isMain: true,
        })}

      {/* How often the phone syncs is the one refresh interval, under Allgemein (Toni,
          2026-11-09): a sentence and the way there, with or without a sync target. */}
      <View style={styles.field}>
        <Text style={styles.hint} accessibilityRole="text">
          {of('intervalMoved')}
        </Text>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.settings.openGeneral')}
          onPress={() => navigation.navigate('General')}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
        >
          <Text style={styles.ghostButtonText} importantForAccessibility="no">
            {t('dialogs.settings.openGeneral')}
          </Text>
        </Pressable>
      </View>

      {status?.configured &&
        button(of('compactNow'), () => void change('compact', actions.compact), {
          work: 'compact',
          running: of('compacting'),
        })}

      {/* Unresolved sync conflicts → the resolution screen. */}
      {status != null && status.conflicts > 0 && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${t('syncStatus.openConflicts')}, ${t('syncStatus.conflict', {
            count: status.conflicts,
          })}`}
          accessibilityLiveRegion="polite"
          onPress={() => navigation.navigate('Conflicts')}
          style={({ pressed }) => [styles.conflictsButton, pressed && styles.pressed]}
        >
          <Text style={styles.conflictsButtonText}>
            {t('syncStatus.openConflicts')} ({status.conflicts})
          </Text>
        </Pressable>
      )}

      {/* End-to-end encryption (§19.7), a property of the dataset. */}
      {status?.configured && (
        <Text ref={encryptionLineRef} style={styles.status} accessibilityRole="text">
          {status.e2e_enabled ? of('e2eActive') : of('e2eInactive')}
        </Text>
      )}
      {status?.configured && (
        <Text style={styles.hint} accessibilityRole="text">
          {status.e2e_enabled ? of('credentialsSyncedNote') : of('credentialsLocalNote')}
        </Text>
      )}
      {status?.configured && status.e2e_enabled && (
        <View style={styles.field}>
          <Text style={styles.label} accessibilityRole="header">
            {of('passphraseChangeTitle')}
          </Text>
          <Text style={styles.hint} accessibilityRole="text">
            {of('passphraseChangeHint')}
          </Text>
          {passphrase(of('passphraseChangeOld'), oldPassphrase, setOldPassphrase)}
          {passphrase(of('passphraseChangeNew'), newPassphrase, setNewPassphrase)}
          {button(
            of('passphraseChangeAction'),
            () =>
              void change('passphrase', () =>
                actions.changePassphrase(oldPassphrase, newPassphrase),
              ),
            { work: 'passphrase', running: of('passphraseChangeRunning') },
          )}
          <Text style={styles.hint} accessibilityRole="text">
            {of('disableE2eHint')}
          </Text>
          {button(
            of('disableE2eAction'),
            () =>
              void changeEncryption('disable', (asker) => actions.decrypt(oldPassphrase, asker)),
            { work: 'disable', running: of('disableE2eRunning') },
          )}
        </View>
      )}
      {status?.configured && !status.e2e_enabled && (
        <View style={styles.field}>
          <Text style={styles.label} accessibilityRole="header">
            {of('enableE2eTitle')}
          </Text>
          <Text style={styles.hint} accessibilityRole="text">
            {of('enableE2eHint')}
          </Text>
          <Text style={styles.warning} accessibilityRole="text">
            {of('enableE2eMultiDeviceWarning')}
          </Text>
          {passphrase(of('enableE2ePassphraseLabel'), firstPassphrase, setFirstPassphrase)}
          {button(
            of('enableE2eAction'),
            () =>
              void changeEncryption('enable', (asker) =>
                actions.encrypt(firstPassphrase, asker),
              ),
            { work: 'enable', running: of('enableE2eRunning') },
          )}
        </View>
      )}

      {/* Whether or not one is chosen: the next is looked at before this one is left. */}
      <View style={styles.field}>
        <Text style={styles.label} accessibilityRole="header">
          {of('targetTitle')}
        </Text>
        <SyncTargetAccountPicker page={page} loadError={loadError} onChanged={onTargetChanged} />
      </View>

      {/* What this device is called belongs to it and outlives a change of target; who takes
          part belongs to the dataset. */}
      <View style={styles.field}>
        <Text style={styles.label} accessibilityRole="header">
          {of('devicesTitle')}
        </Text>
        <SyncDevicesPanel at={isKnown ? at : undefined} />
      </View>

      {/* External data — manual refresh + live status for the external cache. */}
      {hasExternalAccounts && (
        <View style={styles.protocolSection}>
          <Text style={styles.label} accessibilityRole="header">
            {t('cacheRefresh.label')}
          </Text>
          <Text
            style={styles.hint}
            accessibilityRole="text"
            accessibilityLiveRegion="polite"
          >
            {cacheStatusLine}
          </Text>
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ disabled: cacheStatus?.refreshing === true }}
            accessibilityLabel={t('cacheRefresh.refreshNow')}
            disabled={cacheStatus?.refreshing === true}
            onPress={() => void refreshCache()}
            style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
          >
            <Text style={styles.ghostButtonText}>{t('cacheRefresh.refreshNow')}</Text>
          </Pressable>
          {/* Refresh-error surface: which accounts are failing to update,
              per-container details + how stale the visible data is, and a
              re-enter-password hint for auth-shaped errors. Linear rows —
              a screen reader walks them naturally. Silent when healthy. */}
          {failures.map((account) => (
            <View key={account.account_id} style={styles.refreshErrorBox}>
              <Text style={styles.refreshErrorTitle} accessibilityRole="header">
                {words(account.heading)}
              </Text>
              {account.cause === 'auth' && (
                <Text style={styles.refreshErrorAuth} accessibilityRole="text">
                  {t('mobile.refreshErrors.authHint')}
                </Text>
              )}
              {account.note.length > 0 && (
                <Text style={styles.refreshErrorEntry} accessibilityRole="text">
                  {words(account.note)}
                </Text>
              )}
              {/* The way to a grant the system withholds (decision 184). Worded
                  without promising "Allow access…": while the system already
                  grants it again, the account shows no such action until the
                  next pass. */}
              {account.cause === 'access' && (
                <>
                  <Text style={styles.refreshErrorEntry} accessibilityRole="text">
                    {t('mobile.refreshErrors.accessHint')}
                  </Text>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.refreshErrors.openAccounts')}
                    onPress={() => navigation.navigate('Accounts')}
                    style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.ghostButtonText}>
                      {t('mobile.refreshErrors.openAccounts')}
                    </Text>
                  </Pressable>
                </>
              )}
              {account.entries.map((entry) => (
                <Text key={entry.key} style={styles.refreshErrorEntry} accessibilityRole="text">
                  {words(entry.said)}
                </Text>
              ))}
            </View>
          ))}
        </View>
      )}

      <SyncProtocolSection />
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 16 },
    status: { fontSize: 16, color: c.textPrimary, fontWeight: '600' },
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    protocolSection: { gap: 8, marginTop: 8 },
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    primaryButton: {
      paddingVertical: 14,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    primaryPressed: { backgroundColor: c.accentPressed },
    primaryDisabled: { backgroundColor: c.accentDisabled },
    primaryButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    conflictsButton: {
      paddingVertical: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
      alignItems: 'center',
    },
    conflictsButtonText: { fontSize: 16, fontWeight: '700', color: c.danger },
    ghostButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
    refreshErrorBox: {
      marginTop: 10,
      padding: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
      gap: 6,
    },
    refreshErrorTitle: { fontSize: 15, fontWeight: '700', color: c.danger },
    refreshErrorAuth: { fontSize: 14, fontWeight: '600', color: c.textPrimary },
    refreshErrorEntry: { fontSize: 14, color: c.textSecondary },
    pressed: { opacity: 0.7 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    warning: {
      fontSize: 15,
      fontWeight: '600',
      color: c.warning,
      backgroundColor: c.warningBg,
      padding: 12,
      borderRadius: 10,
    },
  });
