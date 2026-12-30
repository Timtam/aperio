import { useCallback, useEffect, useRef, useState } from 'react';
import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Alert,
  findNodeHandle,
  Platform,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';

import {
  type AccountOffer,
  type AccountTold,
  type OsAccessReport,
  readErrorMessage,
} from '@aperio/shared';
import { missingStores, restrictedStores, settingsStores } from '../state/deviceAccess';

import { sayAfterFocusMove, sayAfterFocusMoveEverywhere, showSaid } from '../a11y/said';
import { sayWhole } from '../a11y/speechHold';
import {
  ADAPTER_KIND_DEVICE_CALENDAR,
  listAccounts,
  listAccountsMissingCredentials,
  listAdapterKinds,
  requestDeviceCalendarAccess,
  type AccountRow,
  type AdapterKindInfo,
} from '../api/accounts';
import { AccountFormDialog, type AccountFormOf } from '../components/AccountFormDialog';
import { AppDialog } from '../components/AppDialog';
import { afterModalClosed, askNative } from '../components/askNative';
import { showPrivacyNotice } from '../components/contactsPrivacyNotice';
import { FormScrollView } from '../components/FormScrollView';
import { whenAppLockReleased, whileOsSheetOpen } from '../state/appLock';
import {
  openDeviceAccessSettings,
  refreshDeviceAccessReport,
  repairDeviceAccess,
  requestAndroidCalendarPermission,
  storesPhrase,
  useDeviceAccessReport,
} from '../state/deviceAccessGate';
import { useAccountActions } from '../state/useAccountActions';
import { useActing } from '../state/useContainerActions';
import { useRefreshFailures } from '../state/useRefreshFailures';
import { useThemedStyles, type ThemeColors } from '../theme';

// The accounts: what there is and what can be done with each, a new one, and what an account
// needs to work again. What an account offers, how it is repaired, the form of its adapter
// and every sentence come from the core (`host_core::account_actions`).
//
// Every control has a label of its own; what the buttons of a row do is also an action of
// the row, as VoiceOver reaches nothing inside it. What became of something is said, and the
// focus goes to the row it was about.

/** The device account's badge: which store Aperio may not read. "No access"
 *  when it is all of them (Android has only the calendars). */
function deviceAccessBadge(report: OsAccessReport, t: TFunction): string {
  const missing = missingStores(report);
  if (missing === 'reminders') return t('mobile.deviceAccess.badgeReminders');
  if (missing === 'calendars' && report.tasks != null) {
    return t('mobile.deviceAccess.badgeCalendars');
  }
  return t('mobile.deviceAccess.badge');
}

/** What the repair dialog says: what to change in the OS settings, for the
 *  stores they can change, and what a policy forbids. */
function deviceAccessMessage(
  kind: 'settings' | 'restricted',
  report: OsAccessReport,
  t: TFunction,
): string {
  const restricted = restrictedStores(report);
  const policy =
    restricted === 'none'
      ? ''
      : t('mobile.deviceAccess.restricted', { what: storesPhrase(restricted) });
  if (kind === 'restricted') return policy;
  let settings: string;
  if (Platform.OS === 'android') settings = t('mobile.deviceAccess.settingsAndroid');
  else {
    const stores = settingsStores(report);
    settings =
      stores === 'reminders'
        ? t('mobile.deviceAccess.settingsReminders')
        : stores === 'both'
          ? t('mobile.deviceAccess.settingsBoth')
          : t('mobile.deviceAccess.settingsCalendars');
  }
  return policy ? `${settings} ${policy}` : settings;
}

/** After an unlock, how long a sentence waits for the closing prompt and
 *  cover (the device-access sentences wait as long). */
const AFTER_UNLOCK_SPEECH_MS = 400;

/** How long Android's dialog window takes to fade out before the list is the
 *  window TalkBack reads again (the AppDialog fade). */
const ANDROID_PICKER_FADE_MS = 400;

/** The device-local calendar adapter ships on both phone platforms — iOS
 *  (EventKit: calendars + reminders) and Android (CalendarProvider: calendars
 *  only; no system reminders app). Gates the extra "This device" picker entry,
 *  which adds the account through an OS permission grant rather than a
 *  credential form. */
const DEVICE_KIND_AVAILABLE =
  Platform.OS === 'ios' || Platform.OS === 'android';

export default function AccountsScreen() {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  // Per-account refresh errors: an auth-suspected account gets the same
  // Reconnect affordance as a missing-credential one (a present-but-wrong
  // password is invisible to the keychain probe).
  const failures = useRefreshFailures();
  // What the OS allows the device account, for its "No access" badge and
  // the "Allow access…" repair.
  const deviceAccess = useDeviceAccessReport();
  // The latest of it for an answer given later: a native alert stays up
  // when access comes back meanwhile (it cannot be closed from code).
  const deviceAccessRef = useRef(deviceAccess);
  useEffect(() => {
    deviceAccessRef.current = deviceAccess;
  }, [deviceAccess]);
  const accessBusy = useRef(false);
  // The grant question, once the picker that offered "This device" is gone
  // (`askGrant`, set below; a ref, as the pick that asks for it comes first).
  const askGrantRef = useRef<() => Promise<void>>(async () => {});

  const [accounts, setAccounts] = useState<AccountRow[]>([]);
  // Ids of external accounts whose required keychain secret is absent — the
  // credential-repair set (a token expired, or the row synced from another
  // device without its device-local secret).
  const [missingIds, setMissingIds] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(true);
  const accountsOf = useAccountActions();
  const { actions, act, ask, error, setError } = useActing();
  // Inline account rename (id being edited + its draft name).
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState('');
  // What is typed for an account to work again: its password or token (`signsIn`: no), or
  // the client secret of a registration of its own, before the next sign-in.
  const [repair, setRepair] = useState<{ id: string; label: string; signsIn: boolean } | null>(
    null,
  );
  const [secret, setSecret] = useState('');

  // 'list' shows the accounts and the button for a new one, 'picker' what one can be added
  // for, 'form' the form of one.
  const [mode, setMode] = useState<'list' | 'picker' | 'form'>('list');
  const [form, setForm] = useState<AccountFormOf | null>(null);
  /** Every kind the host knows, named by its adapter. */
  const [kinds, setKinds] = useState<AdapterKindInfo[]>([]);
  /** The phone's own store, named by its own manifest like every other
   *  adapter. Whether to OFFER it is a question about the OS and a permission,
   *  which `DEVICE_KIND_AVAILABLE` answers; what to CALL it is not.
   *
   *  Absent until the listing lands, and it stays absent if that call fails —
   *  which is why the entry it labels is only drawn once it is here. A button
   *  that announced itself as "device_calendar" would be worse than one the
   *  screen honestly does not offer yet. */
  const deviceKind = kinds.find((k) => k.kind === ADAPTER_KIND_DEVICE_CALENDAR);
  // The existing account of a kind that allows one (decision 183): the
  // picker's entry leads to it instead of creating a second. Unknown while
  // the list is loading, when the entry still adds (the core refuses a
  // second one regardless).
  const existingDevice =
    deviceKind?.single_instance === true && !loading
      ? accounts.find((a) => a.adapter_kind === deviceKind.kind)
      : undefined;
  /** What the picker does once it has closed (iOS: after its dismissal,
   *  since another modal cannot open while one is dismissing). */
  const afterPicker = useRef<(() => void) | null>(null);
  const rowTags = useRef<Record<string, number | null>>({});
  const pendingFocusId = useRef<string | null>(null);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  const failed = useCallback(
    (err: unknown) => {
      const message = readErrorMessage(err, t);
      showSaid(setError, message, t('mobile.error', { message }));
    },
    [setError, t],
  );

  const load = useCallback(async () => {
    try {
      const [accs, missing] = await Promise.all([
        listAccounts(i18n.language),
        listAccountsMissingCredentials(i18n.language),
      ]);
      setAccounts(accs);
      setMissingIds(new Set(missing.map((a) => a.id)));
    } catch (err) {
      failed(err);
    } finally {
      setLoading(false);
    }
    // The language is part of the request: each row carries its own
    // adapter's name, resolved by the backend in the language asked for.
  }, [failed, i18n.language]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    let cancelled = false;
    listAdapterKinds(i18n.language)
      .then((all) => {
        if (!cancelled) setKinds(all);
      })
      .catch(() => {
        // A failed probe leaves the picker with only the device entry, which is
        // honest: the screen genuinely does not know what else is available.
      });
    return () => {
      cancelled = true;
    };
    // Re-run when the language changes: each adapter names its own kinds,
    // so the answer is only in the language it was asked for.
  }, [i18n.language]);

  // Move screen-reader focus to the newly created row once the list re-renders.
  useEffect(() => {
    if (pendingFocusId.current == null) return;
    const id = pendingFocusId.current;
    pendingFocusId.current = null;
    const tag = rowTags.current[id];
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, [accounts]);

  const closeForm = useCallback(() => {
    setError(null);
    setForm(null);
    setMode('list');
  }, [setError]);
  const openForm = useCallback(
    (of: AccountFormOf) => {
      setError(null);
      setForm(of);
      setMode('form');
    },
    [setError],
  );

  /** An account stands as `told` says: its row takes the focus, and the notice that comes
   *  with the first contacts follows the sentence. */
  const stands = useCallback(
    async ({ said, answer }: AccountTold) => {
      setForm(null);
      setMode('list');
      pendingFocusId.current = answer?.account?.id ?? null;
      await load();
      await sayWhole(said);
      const notice = answer?.notice;
      if (notice) afterModalClosed(() => void showPrivacyNotice(notice, t, i18n.language));
    },
    [i18n.language, load, t],
  );

  // Add the device-local calendar + reminders account: run the OS permission
  // prompt (the adapter's "auth"), then create the row on a grant. No name field
  // — it gets a fixed localized name; the account is device-local (never synced).
  const addDevice = useCallback(async () => {
    setError(null);
    try {
      // iOS routes the grant through the native EventKit prompt (calendars +
      // reminders); Android requests the CalendarProvider runtime permissions.
      const granted =
        Platform.OS === 'android'
          ? (await whileOsSheetOpen(requestAndroidCalendarPermission)) === 'granted'
          : await whileOsSheetOpen(() => requestDeviceCalendarAccess(true, true));
      // A slow answer may have re-locked the app: what follows is said and
      // shown after the unlock, not under its prompt, and a moment after it,
      // so the closing prompt and cover do not cut the sentence off.
      if (await whenAppLockReleased()) {
        await new Promise((resolve) => setTimeout(resolve, AFTER_UNLOCK_SPEECH_MS));
      }
      if (!granted) {
        // Android asks for the calendars only, and asks again when the
        // device account is picked again (the question that led here closed
        // with its answer); iOS sends to its settings for both stores.
        const message =
          Platform.OS === 'android'
            ? t('dialogs.accounts.deviceAccessDeniedAndroid', {
                add: t('dialogs.accounts.addHeading'),
                device: deviceKind?.name ?? t('dialogs.accounts.deviceDefaultName'),
              })
            : t('dialogs.accounts.deviceAccessDenied');
        showSaid(setError, message);
        return;
      }
      const name = t('dialogs.accounts.deviceDefaultName');
      const told = await act(() => accountsOf.addDevice(name));
      // This grant is the screen's own, not one the next look should
      // announce as new.
      void refreshDeviceAccessReport();
      if (told) await stands(told);
    } catch (err) {
      failed(err);
    }
  }, [accountsOf, act, deviceKind, failed, setError, stands, t]);

  // "Allow access…" on the device account: asks where the OS still asks (and
  // says what came of it), or offers the detour the core names.
  const allowAccess = useCallback(async () => {
    // A guard, not `disabled`: a disabled control strands VoiceOver's focus.
    if (accessBusy.current) return;
    accessBusy.current = true;
    setError(null);
    try {
      const { step, report } = await repairDeviceAccess();
      if (step !== 'done') {
        // A native alert (Toni, 2026-11-30): the detour to the settings is
        // asked; where access is restricted it is a notice with one button.
        const title = t('mobile.deviceAccess.dialogTitle', { name: report.account_names[0] ?? '' });
        const message = deviceAccessMessage(step, report, t);
        if (step === 'settings') {
          const yes = await askNative(
            { title, message, confirm: t('mobile.deviceAccess.openSettings') },
            t('mobile.cancel'),
          );
          // Access that came back while the question was up needs no
          // detour; the foreground check has already said it.
          if (yes && deviceAccessRef.current?.repair !== 'none') {
            void openDeviceAccessSettings();
          }
        } else {
          Alert.alert(title, message, [{ text: t('mobile.deviceAccess.close') }]);
        }
      }
    } catch (err) {
      failed(err);
    } finally {
      accessBusy.current = false;
    }
  }, [failed, setError, t]);

  // The picker's "This device" while one exists: its missing access is
  // repaired, otherwise the existing row is where it leads (decision 182).
  const deviceNeedsAccess =
    existingDevice != null && deviceAccess != null && deviceAccess.repair !== 'none';
  const deviceEntryLabel =
    deviceKind == null
      ? ''
      : existingDevice == null
        ? deviceKind.name
        : deviceNeedsAccess && deviceAccess != null
          ? `${deviceKind.name}, ${deviceAccessBadge(deviceAccess, t)}, ${t('mobile.deviceAccess.allow')}`
          : t('mobile.deviceAccess.alreadyAdded', { name: deviceKind.name });

  const runAfterPicker = useCallback(() => {
    const next = afterPicker.current;
    afterPicker.current = null;
    next?.();
  }, []);

  const pickDevice = useCallback(() => {
    setError(null);
    if (existingDevice == null || deviceKind == null) {
      // The permission of the system stands in for a sign-in: a question says first what it
      // is asked for (Toni, 2026-11-30: native pop-ups for decisions).
      afterPicker.current = () => void askGrantRef.current();
      setMode('list');
      return;
    }
    const target = existingDevice;
    const name = deviceKind.name;
    afterPicker.current = deviceNeedsAccess
      ? () => void allowAccess()
      : () => {
          // Focus first, then the sentence queued behind the row's own
          // read-out, so neither cuts the other off.
          const tag = rowTags.current[target.id];
          if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
          AccessibilityInfo.announceForAccessibilityWithOptions(
            t('mobile.deviceAccess.alreadyAddedSaid', { name }),
            { queue: true },
          );
        };
    // iOS runs it from the picker's onDismiss; elsewhere the effect below,
    // once the list (and the row to focus) is back on screen.
    setMode('list');
  }, [
    allowAccess,
    deviceKind,
    deviceNeedsAccess,
    existingDevice,
    setError,
    t,
  ]);

  // Android has no dismissal callback: run the picker's follow-up after the
  // list has rendered again (the row's focus target exists only then) and
  // the dialog's window has faded, so TalkBack's window change does not cut
  // the sentence off.
  useEffect(() => {
    if (Platform.OS === 'ios' || mode !== 'list' || afterPicker.current == null) return;
    const timer = setTimeout(runAfterPicker, ANDROID_PICKER_FADE_MS);
    return () => clearTimeout(timer);
  }, [mode, runAfterPicker]);

  // "Allow access to this device's calendars?" before the OS prompt, in a
  // native alert; the platform's own wording says what it asks for. A refusal
  // of the OS prompt is said on the screen's error line.
  const askGrant = useCallback(async () => {
    const yes = await askNative(
      {
        title: deviceKind?.name ?? '',
        message: t(
          Platform.OS === 'android'
            ? 'dialogs.accounts.deviceGrantBodyAndroid'
            : 'dialogs.accounts.deviceGrantBody',
        ),
        confirm: t('dialogs.accounts.deviceGrantButton'),
      },
      t('mobile.cancel'),
    );
    if (yes) await addDevice();
  }, [addDevice, deviceKind, t]);
  useEffect(() => {
    askGrantRef.current = askGrant;
  }, [askGrant]);

  const remove = async (account: AccountRow) => {
    const told = await ask((asker) => accountsOf.remove(account.id, asker));
    if (told === null) return;
    await load();
    announce(told.said);
  };

  const startRename = (account: AccountRow) => {
    setEditingId(account.id);
    setEditName(account.display_name);
  };
  const saveRename = async (account: AccountRow) => {
    const told = await act(() => actions.renameAccount(account.id, editName));
    if (told === null) return;
    setEditingId(null);
    pendingFocusId.current = account.id;
    await load();
    sayAfterFocusMoveEverywhere(told.said);
  };

  const resync = async (account: AccountRow) => {
    const told = await act(() => accountsOf.resync(account.id));
    if (told) announce(told.said);
  };

  const startRepair = (id: string, label: string, signsIn: boolean) => {
    setSecret('');
    setRepair({ id, label, signsIn });
  };
  /** The account works again, or the reason why not is said. */
  const repaired = async (account: AccountRow, doing: () => Promise<AccountTold>) => {
    let asksForSecret = false;
    const told = await act(async () => {
      const told = await doing();
      asksForSecret = told.answer?.needs_client_secret === true && repair?.id !== account.id;
      // Then the field for it takes the focus, and the reason is said behind that.
      return asksForSecret ? { ...told, stands: 'partly' as const } : told;
    });
    if (told === null) return;
    if (asksForSecret) {
      startRepair(account.id, t('dialogs.accounts.clientSecretLabel'), true);
      sayAfterFocusMove(told.said);
      return;
    }
    setRepair((open) => (open?.id === account.id ? null : open));
    pendingFocusId.current = account.id;
    await load();
    sayAfterFocusMoveEverywhere(told.said);
  };
  const signInAgain = (account: AccountRow, clientSecret: string | null) =>
    repaired(account, () => accountsOf.signInAgain(account.id, clientSecret));
  const saveRepair = (account: AccountRow, signsIn: boolean) =>
    signsIn
      ? signInAgain(account, secret.trim() || null)
      : repaired(account, () => accountsOf.enterSecret(account.id, secret));

  /** What can be done with a row, in this order, as buttons and as actions of the row. */
  const thingsToDo = (account: AccountRow, needsRepair: boolean, noAccess: boolean) => {
    const { display_name: name, repair: how } = account;
    const of: Record<AccountOffer, { label: string; long: string; run: () => void }> = {
      rename: {
        label: t('mobile.rename'),
        long: t('dialogs.accounts.renameLabel', { name }),
        run: () => startRename(account),
      },
      edit: {
        label: t('mobile.edit'),
        long: t('dialogs.accounts.editAccount', { name }),
        run: () =>
          openForm({ id: account.id, title: t('dialogs.accounts.editTitle', { name }), name }),
      },
      resync: {
        label: t('dialogs.accounts.forceResyncShort'),
        long: t('dialogs.accounts.forceResync', { name }),
        run: () => void resync(account),
      },
      remove: {
        label: t('dialogs.accounts.delete'),
        long: `${t('dialogs.accounts.delete')}: ${name}`,
        run: () => void remove(account),
      },
    };
    return [
      ...(noAccess
        ? [
            {
              key: 'allowAccess',
              label: t('mobile.deviceAccess.allow'),
              long: t('mobile.deviceAccess.allowFor', { name }),
              run: () => void allowAccess(),
            },
          ]
        : []),
      ...(needsRepair && how !== null
        ? [
            {
              key: 'reconnect',
              label: t('dialogs.accounts.reconnect'),
              long: `${t('dialogs.accounts.reconnect')}: ${name}`,
              run: () =>
                how.how === 'sign_in'
                  ? void signInAgain(account, null)
                  : startRepair(account.id, how.label, false),
            },
          ]
        : []),
      ...account.offers.map((offer) => ({ key: offer, ...of[offer] })),
    ];
  };

  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {/* Existing accounts — hidden while the add flow is open so VoiceOver
          can't swipe into the account rows behind the add form (issue #6). */}
      {mode === 'list' && (
        <>
          <Text style={styles.heading} accessibilityRole="header">
            {t('dialogs.accounts.existingHeading')}
          </Text>
          {loading ? (
        <Text style={styles.muted} accessibilityLabel={t('dialogs.accounts.loading')}>
          {t('dialogs.accounts.loading')}
        </Text>
      ) : accounts.length === 0 ? (
        <Text style={styles.muted}>{t('dialogs.accounts.empty')}</Text>
      ) : (
        <View accessibilityRole="list" style={styles.list}>
          {accounts.map((account) => {
            const kindName = account.kind_name || account.adapter_kind;
            const missing = missingIds.has(account.id);
            // A password that is there but wrong, or a sign-in that has run out: only a
            // refresh finds out. Only where the core leads with it (decision 181: a withheld
            // grant comes first, and no password fixes that), and only for an account with
            // something to enter again; what the device's own lacks is the grant of its
            // system.
            const authSuspected =
              account.repair !== null &&
              failures.some((f) => f.account_id === account.id && f.cause === 'auth');
            const noAccess =
              account.adapter_kind === ADAPTER_KIND_DEVICE_CALENDAR &&
              deviceAccess != null &&
              deviceAccess.repair !== 'none';
            const accessBadge =
              noAccess && deviceAccess != null ? deviceAccessBadge(deviceAccess, t) : '';
            // The row's one sentence, in the same order as everywhere else: what only the
            // system can grant comes before a login problem.
            const badge = missing
              ? t('dialogs.accounts.missingBadge')
              : noAccess
                ? accessBadge
                : authSuspected
                  ? t('dialogs.accounts.refreshErrors.badge')
                  : null;
            const rowLabel = [account.display_name, kindName, badge]
              .filter((part) => part !== null)
              .join(', ');
            if (repair?.id === account.id) {
              const saves = repair.signsIn ? t('dialogs.accounts.reconnect') : t('mobile.save');
              return (
                <View key={account.id} style={styles.row}>
                  <TextInput
                    style={styles.editInput}
                    value={secret}
                    onChangeText={setSecret}
                    accessibilityLabel={repair.label}
                    placeholder={repair.label}
                    secureTextEntry
                    autoCapitalize="none"
                    autoCorrect={false}
                    autoFocus
                    returnKeyType="done"
                    onSubmitEditing={() => void saveRepair(account, repair.signsIn)}
                  />
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={saves}
                    onPress={() => void saveRepair(account, repair.signsIn)}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{saves}</Text>
                  </Pressable>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.cancel')}
                    onPress={() => setRepair(null)}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.cancel')}</Text>
                  </Pressable>
                </View>
              );
            }
            if (editingId === account.id) {
              return (
                <View key={account.id} style={styles.row}>
                  <TextInput
                    style={styles.editInput}
                    value={editName}
                    onChangeText={setEditName}
                    accessibilityLabel={t('dialogs.accounts.renameLabel', {
                      name: account.display_name,
                    })}
                    autoFocus
                    returnKeyType="done"
                    onSubmitEditing={() => void saveRename(account)}
                  />
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.save')}
                    onPress={() => void saveRename(account)}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.save')}</Text>
                  </Pressable>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.cancel')}
                    onPress={() => setEditingId(null)}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.cancel')}</Text>
                  </Pressable>
                </View>
              );
            }
            const toDo = thingsToDo(account, missing || authSuspected, noAccess);
            return (
              <View
                key={account.id}
                ref={(node) => {
                  rowTags.current[account.id] = node ? (findNodeHandle(node) ?? null) : null;
                }}
                accessible
                accessibilityRole="text"
                accessibilityLabel={rowLabel}
                accessibilityActions={toDo.map(({ key, label }) => ({ name: key, label }))}
                onAccessibilityAction={({ nativeEvent }) =>
                  toDo.find(({ key }) => key === nativeEvent.actionName)?.run()
                }
                // Stacked, not side by side: up to four buttons next to a
                // flex:1 text block squeezed the NAME to zero width — sighted
                // users saw two truncated buttons and no account at all. The
                // name gets the full row; the actions wrap beneath it.
                style={styles.rowStacked}
              >
                <View style={styles.rowText}>
                  <Text style={styles.accountName}>{account.display_name}</Text>
                  <Text style={styles.accountKind}>{kindName}</Text>
                  {badge !== null && (
                    <Text style={styles.badge} importantForAccessibility="no">
                      {badge}
                    </Text>
                  )}
                </View>
                <View style={styles.rowActions}>
                  {toDo.map(({ key, label, long, run }) => {
                    const takesAway = key === 'remove';
                    return (
                      <Pressable
                        key={key}
                        accessibilityRole="button"
                        accessibilityLabel={long}
                        onPress={run}
                        style={({ pressed }) => [
                          takesAway ? styles.deleteButton : styles.smallButton,
                          pressed && styles.pressed,
                        ]}
                      >
                        <Text style={takesAway ? styles.deleteButtonText : styles.smallButtonText}>
                          {label}
                        </Text>
                      </Pressable>
                    );
                  })}
                </View>
              </View>
            );
          })}
        </View>
      )}
        </>
      )}

      {mode === 'list' && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.accounts.addHeading')}
          onPress={() => setMode('picker')}
          style={({ pressed }) => [
            styles.addButton,
            styles.addHeading,
            pressed && styles.addButtonPressed,
          ]}
        >
          <Text style={styles.addButtonText}>
            {t('dialogs.accounts.addHeading')}
          </Text>
        </Pressable>
      )}

      <AppDialog
        visible={mode === 'picker'}
        title={t('dialogs.accounts.addHeading')}
        cancelLabel={t('mobile.cancel')}
        onCancel={() => setMode('list')}
        onDismiss={Platform.OS === 'ios' ? runAfterPicker : undefined}
      >
        {/* What the adapters here offer, named by them. */}
        {kinds
          .filter((entry) => entry.offered && entry !== deviceKind)
          .map((entry) => (
            <Pressable
              key={entry.kind}
              accessibilityRole="button"
              accessibilityLabel={entry.name}
              onPress={() => openForm({ kind: entry.kind, title: entry.name, name: '' })}
              style={({ pressed }) => [styles.secondaryButton, pressed && styles.pressed]}
            >
              <Text style={styles.secondaryButtonText}>{entry.name}</Text>
            </Pressable>
          ))}
        {DEVICE_KIND_AVAILABLE && deviceKind && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={deviceEntryLabel}
            onPress={pickDevice}
            style={({ pressed }) => [
              styles.secondaryButton,
              pressed && styles.pressed,
            ]}
          >
            <Text style={styles.secondaryButtonText}>{deviceEntryLabel}</Text>
          </Pressable>
        )}
      </AppDialog>

      <AccountFormDialog of={form} onClose={closeForm} onSaved={(told) => void stands(told)} />
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 14 },
    heading: { fontSize: 20, fontWeight: '700', color: c.textPrimary },
    addHeading: { marginTop: 8 },
    list: { gap: 12 },
    row: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 12,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowStacked: {
      gap: 10,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowActions: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
    rowText: { flex: 1, gap: 2 },
    accountName: { fontSize: 18, color: c.textPrimary, fontWeight: '600' },
    accountKind: { fontSize: 14, color: c.textSecondary },
    badge: { fontSize: 13, fontWeight: '700', color: c.danger },
    deleteButton: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
    },
    deleteButtonText: { fontSize: 15, fontWeight: '600', color: c.danger },
    editInput: {
      flex: 1,
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.accent,
      backgroundColor: c.background,
    },
    smallButton: {
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    smallButtonText: { fontSize: 15, fontWeight: '600', color: c.accent },
    pressed: { opacity: 0.7 },
    addButton: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    addButtonPressed: { backgroundColor: c.accentPressed },
    addButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    secondaryButton: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    secondaryButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
    muted: { fontSize: 15, color: c.textSecondary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
