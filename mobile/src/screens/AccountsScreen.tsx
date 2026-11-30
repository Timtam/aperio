import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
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
  type TextInputInstance,
} from 'react-native';

import { useThemedStyles, type ThemeColors } from '../theme';
import {
  Account,
  AdapterKind,
  AdapterKindInfo,
  accountFormSpec,
  connectAccount,
  createAccount,
  listAdapterKinds,
  deleteAccount,
  listAccounts,
  listAccountsMissingCredentials,
  renameAccount,
  requestDeviceCalendarAccess,
  resetAccountSync,
  runAccountAction,
  setAccountSecret,
  testAccountValues,
} from '../api/accounts';
import type { AccountFormAction } from '@aperio/shared';
import { getUserPref, setUserPref } from '../api/prefs';
import {
  connectSchemaAccount,
  reconnectOAuthAccount,
} from '../api/oauth';
import { refreshAccountCache } from '../api/sync';
import { whenAppLockReleased, whileOsSheetOpen } from '../state/appLock';
import {
  openDeviceAccessSettings,
  refreshDeviceAccessReport,
  repairDeviceAccess,
  requestAndroidCalendarPermission,
  storesPhrase,
  useDeviceAccessReport,
} from '../state/deviceAccessGate';
import { useRefreshErrors } from '../state/useRefreshErrors';
import {
  type AccountFormSpec,
  collectValues,
  errorMessage,
  firstMissingField,
  missingStores,
  type OsAccessReport,
  readErrorMessage,
  restrictedStores,
  settingsStores,
} from '@aperio/shared';

import { AccountSchemaForm } from '../components/AccountSchemaForm';

/// Not an adapter's action — the probe every schema-declaring adapter gets, so
/// it shares the one busy slot with the declared ones.
const TEST_ACTION_KEY = '__test__';
import { AppDialog } from '../components/AppDialog';
import ContactsPrivacyNoticeModal from '../components/ContactsPrivacyNoticeModal';
import { FormScrollView } from '../components/FormScrollView';
import { showSaid } from '../a11y/said';

// Accounts management — list + add (credential kinds) + connect (OAuth kinds via
// the browser sign-in flow) + delete, over the Rust Host (statically-embedded
// adapter plugins + the keychain-bridged SecretStore). The non-OAuth kinds use
// the form the adapter itself declares; Google / Microsoft use the host-driven
// native auth session (see OAuthConnectForm).
//
// Accessibility: every control is an addressable element with an explicit
// label; the kind picker is a RadioGroup; deletes are reachable both as a
// visible button and a custom accessibility action; results are announced and
// screen-reader focus is moved to the new row after a create/connect.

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

/** The kinds this screen must not offer through the ordinary form, even
 *  though the host lists them.
 *
 *  Only the device calendar is left: it is added through an OS permission
 *  grant, and gets its own picker entry below. `local` used to be here; the
 *  built-in store declares itself now (`host_core::builtin_adapters`) and
 *  carries `offered: false`, so it drops out for a reason the host stated. */
const HOST_INTERNAL_KINDS: ReadonlySet<AdapterKind> = new Set(['device_calendar']);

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

/** Adapter kinds whose ContactsFeature pulls remote address-book data — the
 *  ones that trigger the one-shot privacy notice on first connect. Mirrors the
 *  desktop CONTACTS_CAPABLE_KINDS. */
const CONTACTS_CAPABLE_KINDS: ReadonlySet<AdapterKind> = new Set<AdapterKind>([
  'google',
  'microsoft_graph',
  'ews',
  'caldav',
]);

/** Frontend-only flag: once acknowledged, the privacy notice never re-appears. */
const PREF_PRIVACY_NOTICE_ACK = 'contacts.privacyNoticeAcknowledged';

export default function AccountsScreen() {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  // Per-account refresh errors: an auth-suspected account gets the same
  // Reconnect affordance as a missing-credential one (a present-but-wrong
  // password is invisible to the keychain probe).
  const { errorsByAccount } = useRefreshErrors();
  // What the OS allows the device account, for its "No access" badge and
  // the "Allow access…" repair.
  const deviceAccess = useDeviceAccessReport();
  // The repair dialog's content is fixed when it opens and kept through the
  // closing fade; `accessDialogOpen` alone shows and hides it.
  const [accessDialog, setAccessDialog] = useState<{
    kind: 'settings' | 'restricted';
    title: string;
    message: string;
  } | null>(null);
  const [accessDialogOpen, setAccessDialogOpen] = useState(false);
  const accessBusy = useRef(false);
  const settingsAfterDismiss = useRef(false);

  const [accounts, setAccounts] = useState<Account[]>([]);
  // Ids of external accounts whose required keychain secret is absent — the
  // credential-repair set (a token expired, or the row synced from another
  // device without its device-local secret).
  const [missingIds, setMissingIds] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // Inline account rename (id being edited + its draft name).
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState('');
  // Inline credential repair (id being repaired + the new secret draft).
  const [repairId, setRepairId] = useState<string | null>(null);
  const [repairSecret, setRepairSecret] = useState('');
  // The one-shot contacts privacy notice: the kind of the just-connected
  // contacts-capable account (null = closed). Frontend-only gating.
  const [privacyNoticeFor, setPrivacyNoticeFor] = useState<AdapterKind | null>(null);

  // Add-form state.
  const [displayName, setDisplayName] = useState('');
  const [submitting, setSubmitting] = useState(false);
  // Which button is running, so exactly one can be busy and the busy one can
  // rename itself. `null` when nothing is.
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [testMessage, setTestMessage] = useState<string | null>(null);
  // Add flow: 'list' shows the connected accounts + an "Add account" button;
  // 'picker' a provider menu; 'credential'/'oauth' the chosen provider's form —
  // replacing the old always-mounted credential + OAuth forms (one long view).
  const [mode, setMode] = useState<
    'list' | 'picker' | 'credential' | 'device' | 'schema'
  >('list');
  // The connect form for a schema-declaring adapter, as that ADAPTER declares
  // it — plus the values collected for it. Nothing in this screen knows what
  // any of the fields mean.
  const [formSpec, setFormSpec] = useState<AccountFormSpec | null>(null);
  const [formValues, setFormValues] = useState<
    Record<string, string | boolean>
  >({});
  const [schemaKind, setSchemaKind] = useState<AdapterKind | null>(null);
  // Non-null while the schema form EDITS this existing account (instead of
  // creating one): submit routes through the host's update path, blank
  // secret fields keep the stored credential.
  const [editingAccountId, setEditingAccountId] = useState<string | null>(null);
  // The edited account's name AT OPEN — the dialog title; the live name
  // field must not rewrite the dialog's accessible label per keystroke.
  const [editingAccountName, setEditingAccountName] = useState('');
  // Monotonic token so only the NEWEST startEdit may commit its state —
  // two quick Edit taps otherwise let whichever spec fetch resolves LAST
  // decide which account the dialog edits.
  const editRequest = useRef(0);
  // Which adapters this build can connect, straight from the host — the picker
  // does not carry the list, because installed plugins decide it.
  const [availableKinds, setAvailableKinds] = useState<AdapterKindInfo[]>([]);
  /** Everything the host reported, host-internal kinds included.
   *
   *  {@link availableKinds} is the half a user can act on; this is the half a
   *  row is NAMED from. Filtering it here would put the app back in the
   *  business of knowing what "local" or "this device" is called. */
  const [namedKinds, setNamedKinds] = useState<AdapterKindInfo[]>([]);
  /** The phone's own store, named by its own manifest like every other
   *  adapter. Whether to OFFER it is a question about the OS and a permission,
   *  which `DEVICE_KIND_AVAILABLE` answers; what to CALL it is not.
   *
   *  Absent until the listing lands, and it stays absent if that call fails —
   *  which is why the entry it labels is only drawn once it is here. A button
   *  that announced itself as "device_calendar" would be worse than one the
   *  screen honestly does not offer yet. */
  const deviceKind = namedKinds.find((k) => k.kind === 'device_calendar');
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
  // Data-account kinds whose plugin is loaded: only those get the Edit
  // action (sync-only backends are edited on the Sync screen, and a
  // missing plugin has no schema to render).
  const editableKinds = useMemo(
    () =>
      new Set(
        availableKinds
          .filter((k) => k.owns_containers)
          .map((k) => k.kind),
      ),
    [availableKinds],
  );

  // The connect form's own name box, so a refused submit can put the cursor
  // where the problem is instead of only saying so.
  const nameInput = useRef<TextInputInstance>(null);
  const rowTags = useRef<Record<string, number | null>>({});
  const pendingFocusId = useRef<string | null>(null);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  // After connecting a contacts-capable account, show the one-shot privacy
  // notice unless it's already been acknowledged (frontend-only pref). Mirrors
  // the desktop AccountsPanel gate.
  const maybeShowPrivacyNotice = useCallback(async (connectedKind: AdapterKind) => {
    if (!CONTACTS_CAPABLE_KINDS.has(connectedKind)) return;
    try {
      const ack = await getUserPref(PREF_PRIVACY_NOTICE_ACK);
      if (ack !== 'true') setPrivacyNoticeFor(connectedKind);
    } catch {
      // Pref read failed — err on showing the notice (privacy-forward).
      setPrivacyNoticeFor(connectedKind);
    }
  }, []);

  const acknowledgePrivacyNotice = useCallback(() => {
    void setUserPref(PREF_PRIVACY_NOTICE_ACK, 'true').catch(() => {});
    setPrivacyNoticeFor(null);
  }, []);

  const load = useCallback(async () => {
    try {
      const [accs, missing] = await Promise.all([
        listAccounts(i18n.language),
        listAccountsMissingCredentials(i18n.language),
      ]);
      setAccounts(accs);
      setMissingIds(new Set(missing.map((a) => a.id)));
    } catch (err) {
      const message = readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    } finally {
      setLoading(false);
    }
    // The language is part of the request: each row carries its own
    // adapter's name, resolved by the backend in the language asked for.
  }, [announce, t, i18n.language]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    let cancelled = false;
    listAdapterKinds(i18n.language)
      .then((kinds) => {
        if (!cancelled) {
          // Everything the host reported, host-internal kinds included: this is
          // what a row is NAMED from, and the built-in store and the device
          // store have rows like any other adapter.
          setNamedKinds(kinds);
          // Storage backends belong here too. Deliberately NOT filtered on
          // `offered`: this list also answers questions ABOUT existing
          // accounts (the repair mode below), so an account whose kind its
          // plugin only adopted must stay describable. `offeredKinds` is the
          // half that may be created. See the desktop twin.
          setAvailableKinds(
            kinds.filter((k) => !HOST_INTERNAL_KINDS.has(k.kind)),
          );
        }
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

  const resetForm = useCallback(() => {
    setDisplayName('');
    setFormValues({});
  }, []);

  // Picker → the chosen provider's form: OAuth kinds open the browser-sign-in
  // form locked to that provider; the rest open the credential form.
  const onPickProvider = useCallback(
    (picked: AdapterKind) => {
      setError(null);
      if (picked === 'device_calendar') {
        // No credentials — the OS permission prompt IS the auth step.
        setMode('device');
        return;
      }
      // Does this adapter declare its own connect form? If so it is rendered
      // from the declaration and connected through the generic path; if not it
      // falls back to the older per-kind table above. Asking the host is what
      // keeps this screen free of per-adapter knowledge.
      void accountFormSpec(picked, i18n.language)
        .then((spec) => {
          if (spec) {
            setSchemaKind(picked);
            setFormSpec(spec);
            setFormValues({});
            setMode('schema');
          } else {
            // No declaration means no plugin serves this kind, so there is
            // nothing to connect to. Say so rather than opening a form that
            // would fail on submit.
            showSaid(setError, t('dialogs.accounts.kindUnavailable'));
          }
        })
        .catch((err) => {
          showSaid(setError, readErrorMessage(err, t));
        });
    },
    [i18n.language, t],
  );

  /** Open the schema form prefilled for an EXISTING account: non-secret
   *  config values verbatim, device-local fields from their prefs slot,
   *  secrets deliberately blank (blank = keep the stored one). The OAuth
   *  client pair is dropped — swapping the client is the reconnect flow's
   *  job — and secret fields lose their required-mark. */
  const startEdit = useCallback(
    (account: Account) => {
      setError(null);
      setTestMessage(null);
      const token = (editRequest.current += 1);
      void accountFormSpec(account.adapter_kind, i18n.language)
        .then(async (spec) => {
          if (editRequest.current !== token) return;
          if (!spec) {
            showSaid(setError, t('dialogs.accounts.pluginMissing'));
            return;
          }
          const oauthKeys = new Set(
            [spec.oauth?.client_id_field, spec.oauth?.client_secret_field].filter(
              (k): k is string => k != null,
            ),
          );
          const editSpec = {
            ...spec,
            // No oauth block: an edit never opens a browser, so the sign-in
            // hints the form renders for one would be lies here.
            oauth: null,
            fields: spec.fields
              .filter((f) => !oauthKeys.has(f.key))
              .map((f) => (f.kind === 'secret' ? { ...f, required: false } : f)),
          };
          let config: Record<string, unknown> = {};
          try {
            config = JSON.parse(account.config_json) as Record<string, unknown>;
          } catch {
            // Unreadable config seeds an empty form; saving rewrites it.
          }
          const seeded: Record<string, string | boolean> = {};
          for (const field of editSpec.fields) {
            if (field.kind === 'secret') continue;
            if (field.device_local) {
              const raw = await getUserPref(
                `account.${account.id}.${field.key}`,
              ).catch(() => null);
              if (raw != null) {
                try {
                  const parsed: unknown = JSON.parse(raw);
                  if (typeof parsed === 'boolean') seeded[field.key] = parsed;
                  else if (parsed != null) {
                    seeded[field.key] = String(parsed as string | number);
                  }
                } catch {
                  seeded[field.key] = raw;
                }
              }
              continue;
            }
            const held = config[field.key];
            if (typeof held === 'boolean') seeded[field.key] = held;
            else if (held != null) seeded[field.key] = String(held as string | number);
          }
          if (editRequest.current !== token) return;
          setSchemaKind(account.adapter_kind);
          setFormSpec(editSpec);
          setFormValues(seeded);
          setDisplayName(account.display_name);
          setEditingAccountName(account.display_name);
          setEditingAccountId(account.id);
          setMode('schema');
        })
        .catch((err) => {
          if (editRequest.current === token) showSaid(setError, readErrorMessage(err, t));
        });
    },
    [i18n.language, t],
  );

  /**
   * Run an action the adapter declared, and merge what it answers back into
   * the form. The host checks the requirements too — this copy only saves a
   * round trip and lets the message name the field the user is standing in.
   */
  const runDeclaredAction = useCallback(
    async (action: AccountFormAction) => {
      if (!schemaKind) return;
      setError(null);
      setTestMessage(null);
      for (const requirement of action.requires) {
        const value = formValues[requirement.field];
        if (typeof value !== 'string' || !value.trim()) {
          setError(requirement.message);
          announce(requirement.message);
          return;
        }
      }
      setBusyAction(action.key);
      try {
        const filled = await runAccountAction(
          schemaKind,
          action.key,
          formValues,
        );
        setFormValues((prev) => ({ ...prev, ...filled }));
        if (action.success) {
          setTestMessage(action.success);
          announce(action.success);
        }
      } catch (err) {
        const message = readErrorMessage(err, t);
        setError(message);
        announce(t('mobile.error', { message }));
      } finally {
        setBusyAction(null);
      }
    },
    [announce, formValues, schemaKind, t],
  );

  /**
   * Probe the entered credentials without saving. The host splits these values
   * with the same schema the connect call uses, so a test and a connect cannot
   * disagree about what a field means.
   */
  const testSchemaConnection = useCallback(async () => {
    if (!schemaKind) return;
    setError(null);
    setTestMessage(null);
    setBusyAction(TEST_ACTION_KEY);
    try {
      await testAccountValues(schemaKind, formValues, editingAccountId ?? undefined);
      const ok = t('dialogs.accounts.testWorks');
      setTestMessage(ok);
      announce(ok);
    } catch (err) {
      const message = readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    } finally {
      setBusyAction(null);
    }
  }, [announce, editingAccountId, formValues, schemaKind, t]);

  /** Connect an adapter that declared its own form. */
  const addFromSchema = useCallback(async () => {
    const name = displayName.trim();
    if (name.length === 0) {
      setError(t('dialogs.accounts.nameRequired'));
      announce(t('dialogs.accounts.nameRequired'));
      // Moving FOCUS is the part that makes this land. The message renders as
      // plain text, and iOS has no live region — `announceForAccessibility` is
      // the only channel, and it is routinely swallowed while focus sits on the
      // button that was just pressed. So the button read as doing nothing at
      // all. Focusing the box speaks its label and puts the cursor in the one
      // place the user has to go next.
      nameInput.current?.focus();
      return;
    }
    if (!formSpec || !schemaKind) return;
    const missing = firstMissingField(formSpec, formValues);
    if (missing) {
      // Already resolved by the host, in the plugin's own words.
      const message = t('dialogs.accounts.fieldRequired', {
        field: missing.label,
      });
      setError(message);
      announce(message);
      return;
    }
    setError(null);
    setSubmitting(true);
    try {
      // EDIT: apply to the existing account through the host's update path —
      // no OAuth exchange, blank secret fields keep the stored credential, and
      // the change travels (account.updated + E2E credential.set).
      if (editingAccountId != null) {
        const updated = await connectAccount({
          adapter_kind: schemaKind,
          display_name: name,
          account_id: editingAccountId,
          values: collectValues(formSpec, formValues),
        });
        resetForm();
        setFormValues({});
        setEditingAccountId(null);
        setMode('list');
        await load();
        pendingFocusId.current = updated.id;
        announce(t('dialogs.accounts.editSaved', { name }));
        void refreshAccountCache(updated.id).catch(() => undefined);
        return;
      }
      // A browser sign-in hands the screen to a native auth session, which is a
      // silent hand-off for a screen reader unless we say so.
      if (formSpec.oauth != null) announce(t('mobile.oauthConnecting'));
      const result = await connectSchemaAccount({
        kind: schemaKind,
        displayName: name,
        values: collectValues(formSpec, formValues),
        hasOauth: formSpec.oauth != null,
      });
      if (result.kind === 'cancelled') {
        // Dismissing the session leaves RN screen-reader focus undefined, so
        // say what happened rather than returning into silence.
        announce(t('mobile.oauthCancelled'));
        return;
      }
      resetForm();
      setFormValues({});
      setMode('list');
      await load();
      pendingFocusId.current = result.account.id;
      announce(t('dialogs.accounts.created', { name }));
      void refreshAccountCache(result.account.id).catch(() => undefined);
      await maybeShowPrivacyNotice(schemaKind);
    } catch (err) {
      // OAUTH_NO_CODE is a typed sentinel, not a sentence — the deleted form
      // used to map it and nothing did afterwards, so the user was shown the
      // token itself.
      const raw = errorMessage(err);
      const message =
        raw === 'OAUTH_NO_CODE' ? t('mobile.oauthNoCode') : readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    } finally {
      setSubmitting(false);
    }
  }, [
    announce,
    displayName,
    editingAccountId,
    formSpec,
    formValues,
    load,
    maybeShowPrivacyNotice,
    resetForm,
    schemaKind,
    t,
  ]);

  const cancelAdd = useCallback(() => {
    resetForm();
    setError(null);
    setTestMessage(null);
    setFormSpec(null);
    setFormValues({});
    setSchemaKind(null);
    setEditingAccountId(null);
    setMode('list');
  }, [resetForm]);


  // Add the device-local calendar + reminders account: run the OS permission
  // prompt (the adapter's "auth"), then create the row on a grant. No name field
  // — it gets a fixed localized name; the account is device-local (never synced).
  const addDevice = useCallback(async () => {
    setError(null);
    setSubmitting(true);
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
        // Android asks for the calendars only, and asks again on the next
        // press; iOS sends to its settings for both stores.
        const message =
          Platform.OS === 'android'
            ? t('dialogs.accounts.deviceAccessDeniedAndroid', {
                button: t('dialogs.accounts.deviceGrantButton'),
              })
            : t('dialogs.accounts.deviceAccessDenied');
        setError(message);
        announce(message);
        return;
      }
      const created = await createAccount({
        adapter_kind: 'device_calendar',
        display_name: t('dialogs.accounts.deviceDefaultName'),
        config_json: '{}',
      });
      setMode('list');
      await load();
      pendingFocusId.current = created.id;
      announce(t('dialogs.accounts.created', { name: created.display_name }));
      // Warm the device calendar's events into the cache now (see `add`).
      void refreshAccountCache(created.id).catch(() => undefined);
      // This grant is the screen's own, not one the next look should
      // announce as new.
      void refreshDeviceAccessReport();
    } catch (err) {
      const message = readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    } finally {
      setSubmitting(false);
    }
  }, [announce, load, t]);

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
        setAccessDialog({
          kind: step,
          title: t('mobile.deviceAccess.dialogTitle', { name: report.account_names[0] ?? '' }),
          message: deviceAccessMessage(step, report, t),
        });
        setAccessDialogOpen(true);
      }
    } catch (err) {
      const message = readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    } finally {
      accessBusy.current = false;
    }
  }, [announce, t]);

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
    if (existingDevice == null || deviceKind == null) {
      onPickProvider('device_calendar');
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
    onPickProvider,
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

  const confirmAccessSettings = useCallback(() => {
    setAccessDialogOpen(false);
    // iOS will not open another app while the dialog is still dismissing.
    if (Platform.OS === 'ios') settingsAfterDismiss.current = true;
    else void openDeviceAccessSettings();
  }, []);

  const afterAccessDialog = useCallback(() => {
    if (!settingsAfterDismiss.current) return;
    settingsAfterDismiss.current = false;
    void openDeviceAccessSettings();
  }, []);

  // Access came back while the dialog was up (the user went to the settings
  // and returned on their own): it has nothing left to say.
  useEffect(() => {
    if (accessDialogOpen && deviceAccess?.repair === 'none') setAccessDialogOpen(false);
  }, [accessDialogOpen, deviceAccess]);

  const remove = useCallback(
    (account: Account) => {
      // Deleting an account drops its device-local credentials + its synced
      // containers from view — confirm first (destructive, irreversible bar a
      // re-add). The swipe action + the row's Delete button both route here.
      Alert.alert(
        t('dialogs.accounts.deleteTitle'),
        t('dialogs.accounts.deleteMessage', { name: account.display_name }),
        [
          { text: t('mobile.cancel'), style: 'cancel' },
          {
            text: t('dialogs.accounts.delete'),
            style: 'destructive',
            onPress: () => {
              void (async () => {
                setError(null);
                try {
                  await deleteAccount(account.id);
                  await load();
                  announce(t('mobile.deleted', { title: account.display_name }));
                } catch (err) {
                  const message = readErrorMessage(err, t);
                  setError(message);
                  announce(t('mobile.error', { message }));
                }
              })();
            },
          },
        ],
      );
    },
    [announce, load, t],
  );

  const startRename = useCallback((account: Account) => {
    setEditingId(account.id);
    setEditName(account.display_name);
  }, []);

  const cancelRename = useCallback(() => {
    setEditingId(null);
    setEditName('');
  }, []);

  const saveRename = useCallback(
    async (account: Account) => {
      const name = editName.trim();
      if (name.length === 0) {
        setError(t('dialogs.accounts.nameRequired'));
        announce(t('dialogs.accounts.nameRequired'));
        return;
      }
      setError(null);
      try {
        await renameAccount(account.id, name);
        setEditingId(null);
        pendingFocusId.current = account.id;
        await load();
        announce(t('dialogs.accounts.renamed', { name }));
      } catch (err) {
        const message = readErrorMessage(err, t);
        setError(message);
        announce(t('mobile.error', { message }));
      }
    },
    [announce, editName, load, t],
  );

  const startRepair = useCallback((account: Account) => {
    setRepairId(account.id);
    setRepairSecret('');
  }, []);

  const cancelRepair = useCallback(() => {
    setRepairId(null);
    setRepairSecret('');
  }, []);

  // Re-run the provider sign-in for an OAuth account whose token expired — fresh
  // tokens land under the existing account id (its calendars / overrides stay).
  // A browser dismiss / declined consent is silent; a real failure surfaces.
  // A second device may not hold the bring-your-own OAuth client secret. The
  // exchange then fails with `client_secret_required`; this row's inline field
  // collects it and the retry passes it along. Typed value lives here, not in
  // the row, so a re-render never wipes it mid-flow.
  const [oauthSecretId, setOauthSecretId] = useState<string | null>(null);
  const [oauthSecret, setOauthSecret] = useState('');

  const reconnectOauth = useCallback(
    async (account: Account, clientSecret?: string) => {
      setError(null);
      try {
        announce(t('mobile.oauthConnecting'));
        const result = await reconnectOAuthAccount(account, clientSecret);
        if (result.kind === 'cancelled') {
          announce(t('mobile.oauthCancelled'));
          return;
        }
        pendingFocusId.current = account.id;
        setOauthSecretId(null);
        setOauthSecret('');
        await load();
        announce(
          t('dialogs.accounts.credentialUpdated', { name: account.display_name }),
        );
        // Retry the failing containers right away — storing the grant alone
        // never contacts the provider, so the refresh-error warning would
        // otherwise outlive the repair until the next scheduled pass.
        void refreshAccountCache(account.id).catch(() => undefined);
      } catch (err) {
        if ((err as { code?: string })?.code === 'client_secret_required') {
          // Not a dead end: reveal the field and say what is needed.
          setOauthSecretId(account.id);
          const message = t('dialogs.accounts.clientSecretNeeded');
          setError(message);
          announce(message);
          return;
        }
        const raw = errorMessage(err);
        const message =
          raw === 'OAUTH_NO_CODE' ? t('mobile.oauthNoCode') : readErrorMessage(err, t);
        setError(message);
        announce(t('mobile.error', { message }));
      }
    },
    [announce, load, t],
  );

  // Force a full cold re-sync of one external account: clears its delta tokens +
  // cached window, then kicks a warm pass so each container re-bootstraps from
  // the provider. The recovery path for a "stuck" external cache (a bootstrap
  // that cached an incomplete set as complete → events that exist on the device
  // never show here). Credentials are untouched — no re-auth.
  const resyncAccount = useCallback(
    async (account: Account) => {
      setError(null);
      try {
        await resetAccountSync(account.id);
        announce(
          t('dialogs.accounts.resyncStarted', { name: account.display_name }),
        );
      } catch (err) {
        const message = readErrorMessage(err, t);
        setError(message);
        announce(t('mobile.error', { message }));
      }
    },
    [announce, t],
  );

  const saveRepair = useCallback(
    async (account: Account) => {
      const value = repairSecret.trim();
      if (value.length === 0) {
        setError(t('dialogs.accounts.newCredentialLabel'));
        announce(t('dialogs.accounts.newCredentialLabel'));
        return;
      }
      setError(null);
      try {
        await setAccountSecret(account.id, value);
        setRepairId(null);
        setRepairSecret('');
        pendingFocusId.current = account.id;
        await load();
        announce(
          t('dialogs.accounts.credentialUpdated', { name: account.display_name }),
        );
        // Same rationale as reconnectOauth: retry now so the error surface
        // reflects the repair (or a still-wrong password) promptly.
        void refreshAccountCache(account.id).catch(() => undefined);
      } catch (err) {
        // The secret stays in place on a registration failure — let the user
        // retry without re-typing (the field is still open).
        const message = readErrorMessage(err, t);
        setError(message);
        announce(t('mobile.error', { message }));
      }
    },
    [announce, load, repairSecret, t],
  );

  return (
    <>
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
            const isLocal = account.adapter_kind === 'local';
            const kindName = account.kind_name || account.adapter_kind;
            const missing = missingIds.has(account.id);
            // Whether a repair is a paste or a sign-in is the ADAPTER's
            // statement, carried on the kind listing. Unknown kinds (a plugin
            // that was disabled since the account was made) fall to the paste
            // path, which fails visibly rather than opening a browser at
            // nothing.
            const oauth =
              availableKinds.find((k) => k.kind === account.adapter_kind)
                ?.declares_oauth === true;
            // A present-but-WRONG credential (revoked app password, expired
            // OAuth grant) never lands in `missing` — the refresh-error
            // surface flags it, and the same Reconnect affordance is the fix.
            //
            // Only when the core leads with a login problem (decision 181:
            // a withheld grant comes first, and no password fixes that), and
            // only for a kind that has a credential to re-enter at all: the
            // device's own store has none, and its repair is the OS's grant.
            const kindInfo = namedKinds.find((k) => k.kind === account.adapter_kind);
            const credentialed =
              kindInfo == null || kindInfo.declares_account_schema || kindInfo.declares_oauth;
            const authSuspected =
              errorsByAccount.get(account.id)?.cause === 'auth' && credentialed;
            const needsReconnect = missing || authSuspected;
            // The OS withholds the device's own calendars: the repair is the
            // OS's grant, not a credential.
            const noAccess =
              account.adapter_kind === 'device_calendar' &&
              deviceAccess != null &&
              deviceAccess.repair !== 'none';
            const accessBadge =
              noAccess && deviceAccess != null ? deviceAccessBadge(deviceAccess, t) : '';
            // Fold the credential state into the row's single SR label; a
            // "Reconnect" affordance follows for both kinds (OAuth re-runs the
            // provider sign-in; others reveal the inline secret field).
            // The same order as everywhere else: what only the system can
            // grant comes before a login problem.
            const rowLabel = missing
              ? `${account.display_name}, ${kindName}, ${t('dialogs.accounts.missingBadge')}`
              : noAccess
                ? `${account.display_name}, ${kindName}, ${accessBadge}`
                : authSuspected
                  ? `${account.display_name}, ${kindName}, ${t('dialogs.accounts.refreshErrors.badge')}`
                  : `${account.display_name}, ${kindName}`;
            if (repairId === account.id) {
              return (
                <View key={account.id} style={styles.row}>
                  <TextInput
                    style={styles.editInput}
                    value={repairSecret}
                    onChangeText={setRepairSecret}
                    accessibilityLabel={t('dialogs.accounts.newCredentialLabel')}
                    secureTextEntry
                    autoCapitalize="none"
                    autoCorrect={false}
                    autoFocus
                    returnKeyType="done"
                    onSubmitEditing={() => void saveRepair(account)}
                  />
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.save')}
                    onPress={() => void saveRepair(account)}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.save')}</Text>
                  </Pressable>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.cancel')}
                    onPress={cancelRepair}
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
                    onPress={cancelRename}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.cancel')}</Text>
                  </Pressable>
                </View>
              );
            }
            return (
              <View
                key={account.id}
                ref={(node) => {
                  rowTags.current[account.id] = node ? (findNodeHandle(node) ?? null) : null;
                }}
                accessible
                accessibilityRole="text"
                accessibilityLabel={rowLabel}
                accessibilityActions={
                  isLocal
                    ? undefined
                    : [
                        ...(noAccess
                          ? [{ name: 'allowAccess', label: t('mobile.deviceAccess.allow') }]
                          : []),
                        ...(needsReconnect
                          ? [{ name: 'reconnect', label: t('dialogs.accounts.reconnect') }]
                          : []),
                        { name: 'rename', label: t('mobile.rename') },
                        ...(editableKinds.has(account.adapter_kind)
                          ? [{ name: 'edit', label: t('mobile.edit') }]
                          : []),
                        { name: 'resync', label: t('dialogs.accounts.forceResyncShort') },
                        { name: 'delete', label: t('dialogs.accounts.delete') },
                      ]
                }
                onAccessibilityAction={(e) => {
                  if (e.nativeEvent.actionName === 'delete') void remove(account);
                  else if (e.nativeEvent.actionName === 'rename') startRename(account);
                  else if (e.nativeEvent.actionName === 'edit') startEdit(account);
                  else if (e.nativeEvent.actionName === 'resync') void resyncAccount(account);
                  else if (e.nativeEvent.actionName === 'allowAccess') void allowAccess();
                  else if (e.nativeEvent.actionName === 'reconnect') {
                    // OAuth re-runs the provider sign-in; others reveal the
                    // inline credential field.
                    if (oauth) void reconnectOauth(account);
                    else startRepair(account);
                  }
                }}
                // Stacked, not side by side: up to four buttons next to a
                // flex:1 text block squeezed the NAME to zero width — sighted
                // users saw two truncated buttons and no account at all. The
                // name gets the full row; the actions wrap beneath it.
                style={styles.rowStacked}
              >
                <View style={styles.rowText}>
                  <Text style={styles.accountName}>{account.display_name}</Text>
                  <Text style={styles.accountKind}>{kindName}</Text>
                  {missing ? (
                    <Text style={styles.badge} importantForAccessibility="no">
                      {t('dialogs.accounts.missingBadge')}
                    </Text>
                  ) : noAccess ? (
                    <Text style={styles.badge} importantForAccessibility="no">
                      {accessBadge}
                    </Text>
                  ) : authSuspected ? (
                    <Text style={styles.badge} importantForAccessibility="no">
                      {t('dialogs.accounts.refreshErrors.badge')}
                    </Text>
                  ) : null}
                </View>
                {!isLocal && (
                  <View style={styles.rowActions}>
                    {oauthSecretId === account.id && (
                      <TextInput
                        style={styles.editInput}
                        value={oauthSecret}
                        onChangeText={setOauthSecret}
                        accessibilityLabel={t('dialogs.accounts.clientSecretLabel')}
                        placeholder={t('dialogs.accounts.clientSecretLabel')}
                        secureTextEntry
                        autoCapitalize="none"
                        autoCorrect={false}
                        autoFocus
                        returnKeyType="done"
                        onSubmitEditing={() =>
                          void reconnectOauth(account, oauthSecret)
                        }
                      />
                    )}
                    {noAccess && (
                      <Pressable
                        accessibilityRole="button"
                        accessibilityLabel={t('mobile.deviceAccess.allowFor', {
                          name: account.display_name,
                        })}
                        onPress={() => void allowAccess()}
                        style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                      >
                        <Text style={styles.smallButtonText}>
                          {t('mobile.deviceAccess.allow')}
                        </Text>
                      </Pressable>
                    )}
                    {needsReconnect && (
                      <Pressable
                        accessibilityRole="button"
                        accessibilityLabel={`${t('dialogs.accounts.reconnect')}: ${account.display_name}`}
                        onPress={() =>
                          oauth
                            ? void reconnectOauth(
                                account,
                                oauthSecretId === account.id
                                  ? oauthSecret
                                  : undefined,
                              )
                            : startRepair(account)
                        }
                        style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                      >
                        <Text style={styles.smallButtonText}>
                          {t('dialogs.accounts.reconnect')}
                        </Text>
                      </Pressable>
                    )}
                    <Pressable
                      accessibilityRole="button"
                      accessibilityLabel={t('dialogs.accounts.renameLabel', {
                        name: account.display_name,
                      })}
                      onPress={() => startRename(account)}
                      style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                    >
                      <Text style={styles.smallButtonText}>{t('mobile.rename')}</Text>
                    </Pressable>
                    {editableKinds.has(account.adapter_kind) && (
                      <Pressable
                        accessibilityRole="button"
                        accessibilityLabel={t('dialogs.accounts.editAccount', {
                          name: account.display_name,
                        })}
                        onPress={() => startEdit(account)}
                        style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                      >
                        <Text style={styles.smallButtonText}>{t('mobile.edit')}</Text>
                      </Pressable>
                    )}
                    <Pressable
                      accessibilityRole="button"
                      accessibilityLabel={t('dialogs.accounts.forceResync', {
                        name: account.display_name,
                      })}
                      onPress={() => void resyncAccount(account)}
                      style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                    >
                      <Text style={styles.smallButtonText}>
                        {t('dialogs.accounts.forceResyncShort')}
                      </Text>
                    </Pressable>
                    <Pressable
                      accessibilityRole="button"
                      accessibilityLabel={`${t('dialogs.accounts.delete')}: ${account.display_name}`}
                      onPress={() => void remove(account)}
                      style={({ pressed }) => [styles.deleteButton, pressed && styles.pressed]}
                    >
                      <Text style={styles.deleteButtonText}>{t('dialogs.accounts.delete')}</Text>
                    </Pressable>
                  </View>
                )}
              </View>
            );
          })}
        </View>
      )}
        </>
      )}

      {/* Add flow — "Add account" → a provider picker → the chosen provider's
          form. Only one stage renders at a time; the old screen mounted both
          the credential and OAuth add-forms inline, making it very long. */}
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
        onCancel={cancelAdd}
        onDismiss={Platform.OS === 'ios' ? runAfterPicker : undefined}
      >
        {/* Whatever the host reported, minus the kinds no plugin can create
            an account for any more. A bundled adapter gets its translated
            name; anything else falls back to the plugin's own, which beats a
            missing-key marker. */}
        {availableKinds
          .filter((entry) => entry.offered)
          .map((entry) => {
          const label = entry.name;
          return (
            <Pressable
              key={entry.kind}
              accessibilityRole="button"
              accessibilityLabel={label}
              onPress={() => onPickProvider(entry.kind)}
              style={({ pressed }) => [
                styles.secondaryButton,
                pressed && styles.pressed,
              ]}
            >
              <Text style={styles.secondaryButtonText}>{label}</Text>
            </Pressable>
          );
        })}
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

      {/* An adapter that declares its own connect form renders it straight
          from the declaration — no branch here, and none needed when the next
          adapter arrives. */}
      <AppDialog
        visible={mode === 'schema' && formSpec != null}
        title={
          editingAccountId != null
            ? t('dialogs.accounts.editTitle', { name: editingAccountName })
            : schemaKind
              ? // The kind was picked from the listing a moment ago, so its
                // entry is there; the empty string is the type's problem, not a
                // case a user reaches.
                (namedKinds.find((k) => k.kind === schemaKind)?.name ?? '')
              : ''
        }
        confirmLabel={
          editingAccountId != null
            ? t('mobile.save')
            : t('dialogs.accounts.add')
        }
        cancelLabel={t('mobile.cancel')}
        onConfirm={() => void addFromSchema()}
        onCancel={cancelAdd}
        busy={submitting}
      >
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>{t('dialogs.accounts.nameLabel')}</Text>
          <TextInput
            ref={nameInput}
            style={styles.input}
            value={displayName}
            onChangeText={setDisplayName}
            placeholder={t('dialogs.accounts.namePlaceholder')}
            accessibilityLabel={t('dialogs.accounts.nameLabel')}
          />
        </View>
        {editingAccountId != null && (
          <Text style={styles.hint} accessibilityRole="text">
            {t('dialogs.accounts.editSecretsHint')}
          </Text>
        )}
        {formSpec && (
          <AccountSchemaForm
            spec={formSpec}
            values={formValues}
            onChange={(key, value) => {
              setTestMessage(null);
              setFormValues((prev) => ({ ...prev, [key]: value }));
            }}
          />
        )}
        {/* One button per action the adapter declared, then the probe every
            schema-declaring adapter gets. No adapter is named here. */}
        {(formSpec?.actions ?? []).map((action) => (
          <Pressable
            key={action.key}
            accessibilityRole="button"
            accessibilityLabel={action.label}
            accessibilityHint={action.hint ?? undefined}
            accessibilityState={{ disabled: busyAction != null || submitting }}
            disabled={busyAction != null || submitting}
            onPress={() => void runDeclaredAction(action)}
            style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
          >
            <Text style={styles.addButtonText}>
              {busyAction === action.key && action.busy_label
                ? action.busy_label
                : action.label}
            </Text>
          </Pressable>
        ))}
        {/* Left out entirely for an adapter with nothing a probe could use.
            The core answers that — see `supports_credential_test` — because the
            same rule decides whether the probe refuses. A button that can only
            fail is worse than no button. */}
        {formSpec?.supports_credential_test && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('dialogs.accounts.testConnection')}
            accessibilityState={{ disabled: busyAction != null || submitting }}
            disabled={busyAction != null || submitting}
            onPress={() => void testSchemaConnection()}
            style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
          >
            <Text style={styles.addButtonText}>
              {busyAction === TEST_ACTION_KEY
                ? t('dialogs.accounts.testing')
                : t('dialogs.accounts.testConnection')}
            </Text>
          </Pressable>
        )}
        {testMessage != null && (
          <Text style={styles.hint} accessibilityLiveRegion="polite">
            {testMessage}
          </Text>
        )}
        {error != null && <Text style={styles.error}>{error}</Text>}
      </AppDialog>

      <AppDialog
        visible={mode === 'device'}
        title={deviceKind?.name ?? ''}
        confirmLabel={t('dialogs.accounts.deviceGrantButton')}
        cancelLabel={t('mobile.cancel')}
        onConfirm={() => void addDevice()}
        onCancel={cancelAdd}
        busy={submitting}
      >
        <Text style={styles.deviceGrantBody}>
          {t(
            Platform.OS === 'android'
              ? 'dialogs.accounts.deviceGrantBodyAndroid'
              : 'dialogs.accounts.deviceGrantBody',
          )}
        </Text>
        {/* A refusal said while a prompt or cover was closing can be cut
            off; here it can be found again. */}
        {error != null && <Text style={styles.error}>{error}</Text>}
      </AppDialog>

      <AppDialog
        visible={accessDialogOpen && accessDialog != null}
        title={accessDialog?.title ?? ''}
        message={accessDialog?.message}
        confirmLabel={
          accessDialog?.kind === 'settings' ? t('mobile.deviceAccess.openSettings') : undefined
        }
        cancelLabel={
          accessDialog?.kind === 'settings' ? t('mobile.cancel') : t('mobile.deviceAccess.close')
        }
        onConfirm={accessDialog?.kind === 'settings' ? confirmAccessSettings : undefined}
        onCancel={() => setAccessDialogOpen(false)}
        onDismiss={Platform.OS === 'ios' ? afterAccessDialog : undefined}
      />
    </FormScrollView>
    {/* One-shot contacts privacy notice (app-modal; overlays the screen). */}
    <ContactsPrivacyNoticeModal
      adapterKind={privacyNoticeFor}
      onAcknowledge={acknowledgePrivacyNotice}
    />
    </>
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
    hint: { fontSize: 13, color: c.textSecondary, lineHeight: 18 },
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
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    deviceGrantBody: { fontSize: 15, lineHeight: 21, color: c.textPrimary },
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
    discoverButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    discoverButtonDisabled: { opacity: 0.5 },
    discoverButtonText: { fontSize: 15, fontWeight: '600', color: c.link },
    muted: { fontSize: 15, color: c.textSecondary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
