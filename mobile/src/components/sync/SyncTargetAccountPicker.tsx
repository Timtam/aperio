import { useFocusEffect, useNavigation } from '@react-navigation/native';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  fingerprintDeclined,
  joinDatasetQuestion,
  needsDatasetPassphrase,
  needsFingerprint,
  readErrorMessage,
} from '@aperio/shared';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInstance,
} from 'react-native';

import {
  listAccounts,
  listAdapterKinds,
  type Account,
  type AdapterKindInfo,
} from '../../api/accounts';
import {
  forgetSftpHostKey,
  previewSyncAccount,
  previewSyncAccountHostKey,
  selectSyncAccount,
  syncAccountHostKeyPin,
  trustSftpHostKey,
  type HostKeyPinInfo,
  type HostKeyPreview,
} from '../../api/sync';
import { syncErrorCode, useSyncErrorMessage } from '../../api/syncErrorMessage';
import { useThemedStyles, type ThemeColors } from '../../theme';
import { formatLongDateTime } from '../../intl/dateFormat';
import { askHostKeyTrust } from './askHostKeyTrust';
import { askNative } from '../askNative';

/**
 * Settings → Sync, the target half: WHICH of the user's accounts holds the
 * dataset.
 *
 * It used to ask a different question — what kind of target, and what are its
 * host, path and password — through
 * a form with a block per backend. The first-launch wizard still asks that —
 * through [`SyncTargetSchemaForm`](./SyncTargetSchemaForm.tsx), whose fields
 * come from the plugin's own schema — because a fresh install has no accounts
 * yet and has to create its first one while deciding whether to join a dataset
 * or start one. Everywhere else the account is already there: added under
 * Settings → Accounts, or carried in by a restore. So this asks the only
 * question that is left, and it asks it about rows rather than about
 * protocols.
 *
 * The desktop twin is `src/components/sync/SyncTargetAccountPicker.tsx`; same
 * behaviour, different markup — a phone has no master/detail listbox, so the
 * detail pane's contents ride on the row instead.
 *
 * ## Where the list comes from
 *
 * `listAdapterKinds()` → the kinds whose plugin declares the `sync` capability
 * (`can_sync`), intersected with the accounts that exist. Not a list of names
 * here: the host computes `can_sync` off the manifest, so a plugin that starts
 * being able to hold a dataset appears in this list by shipping, and one that
 * is disabled drops out of it.
 *
 * ## Accessibility
 *
 * - Each account is one addressable row whose accessible name is
 *   "{name}, {kind}, {does it hold the dataset}" — the same sentence the
 *   desktop listbox speaks, so swiping through says which row the dataset is on
 *   without the user having to go and look. Both halves are TRANSLATED phrases
 *   about the DATASET, never a platform state word: `selected`/`checked` stay
 *   English on iOS (see `src/a11y/roles.ts`), and on desktop the same summary
 *   rides beside a listbox `aria-selected` that means something else entirely
 *   ("whose detail pane is showing"), so it must not sound like a selection.
 * - The list says nothing until it has looked: an empty list on the first
 *   render is a loading state, and a FAILED load is its own message — not
 *   "none of your accounts can hold a dataset".
 * - Acting on a row is a real button AND a custom accessibility action, the
 *   pattern the accounts screen already uses, so a rotor user never has to hunt
 *   for the affordance.
 * - Focus after a change lands on the status note at the top, which is the one
 *   node that survives every state change here AND whose text is the new state
 *   — the pressed button is not, because "Sync through X" is replaced by "this
 *   account holds the dataset" the moment it succeeds.
 * - A refusal is ANNOUNCED and focus moves onto it, both imperatively in the
 *   handler and both carrying the same sentence. Not a live region: TalkBack
 *   speaks one of those on its own and would then say the refusal twice, and
 *   an effect keyed on the message never re-runs when the same refusal is set
 *   twice, so a second press against the same dead server left the cursor
 *   standing where it was. Same arrangement as the desktop twin.
 * - The pinned fingerprint (§19.5) rides on the row it belongs to, with the
 *   action that drops it. A decision this device made about a server has to be
 *   revocable, and it is read WITHOUT touching the network — the moment a user
 *   most wants to withdraw trust is the moment that server is behaving oddly.
 *   Dropping it is confirmed first, and the confirmation names the server.
 * - The START of a probe is announced. `accessibilityState.busy` has no
 *   VoiceOver equivalent and a changed label is not re-read for the element
 *   that already has focus — and on iOS the row is one accessible element, so
 *   the button inside it is not reachable at all and its label is never
 *   spoken. Without the announcement the whole `test_connection` +
 *   `fetch_meta` round trip passed in silence.
 */

export interface SyncTargetAccountPickerProps {
  /** The account this device syncs through, or `null` for none. */
  currentAccountId: string | null;
  /**
   * Whether this device is actually syncing through it — the host's own
   * `configured`, not the stored pointer. `null` while that is still unknown.
   *
   * The two disagree after a start-up restore that refused: a locked keychain,
   * a credential that is gone or an unconfirmed host key all leave the pointer
   * (and therefore the row) exactly where it was while nothing syncs. Without
   * this the picker stated the pointer as fact — "this device syncs through
   * X", "holds the sync dataset" — on a screen whose status line said the
   * opposite, and offered no control on the one row that needed one.
   */
  active: boolean | null;
  /** Re-read the screen's summary + status after the choice changed. */
  onChanged: () => void | Promise<void>;
}

export function SyncTargetAccountPicker({
  currentAccountId,
  active,
  onChanged,
}: SyncTargetAccountPickerProps) {
  const { t, i18n } = useTranslation();
  const messageForError = useSyncErrorMessage();
  const navigation = useNavigation();
  const styles = useThemedStyles(makeStyles);

  const [accounts, setAccounts] = useState<Account[]>([]);
  const [syncKinds, setSyncKinds] = useState<AdapterKindInfo[]>([]);
  /** False until the first load has answered — one way or the other. Without
   *  it the empty list on the first render is stated as a FACT ("none of your
   *  accounts can hold a dataset"), which is a lie the user has no way to
   *  distinguish from the truth. */
  const [loaded, setLoaded] = useState(false);
  /** Set when the load itself failed. A failed load leaves the same empty
   *  list; saying "you have no suitable account" for it would be the same lie
   *  made permanent — and it used to be swallowed into `[]`. */
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Set when this device's key does not open the dataset, so the passphrase
   *  field appears on that account — the only way out of that state. */
  const [keyMismatchId, setKeyMismatchId] = useState<string | null>(null);
  const [passphraseDraft, setPassphraseDraft] = useState('');
  /** The §19.5 gesture, offered for exactly the account that was refused
   *  instead of a message the user has no way to act on: asks whether to
   *  trust the freshly-probed fingerprint (`askTrust`, set below; a ref, as
   *  the select it follows comes first and the trust's yes selects again). */
  const trustRef = useRef<(account: Account, preview: HostKeyPreview) => Promise<void>>(
    async () => {},
  );
  /** Every listed account's host-key pin, keyed by account id. Absent = its
   *  adapter pins none, or the read has not answered yet. Read for the whole
   *  (short) list rather than per selection: this screen has no detail pane, so
   *  the fingerprint has to ride on the row itself. */
  const [pins, setPins] = useState<Record<string, HostKeyPinInfo>>({});

  // The one node that outlives every state change in here, and whose text IS
  // the state. See the component doc.
  const statusRef = useRef<TextInstance>(null);
  const errorRef = useRef<TextInstance>(null);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  const focusOn = useCallback((node: TextInstance | null) => {
    const tag = node ? findNodeHandle(node) : null;
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, []);

  const reload = useCallback(async () => {
    try {
      const [accs, kinds] = await Promise.all([
        listAccounts(),
        listAdapterKinds(i18n.language),
      ]);
      setAccounts(accs);
      setSyncKinds(kinds.filter((k) => k.can_sync));
      setLoadError(null);
      // The pins, alongside. Local reads, one per account, and a failure is
      // simply an account with nothing to say here — never an error over a
      // picker whose real job succeeded.
      const found: Record<string, HostKeyPinInfo> = {};
      await Promise.all(
        accs.map(async (a) => {
          try {
            const info = await syncAccountHostKeyPin(a.id);
            if (info?.fingerprint) found[a.id] = info;
          } catch {
            // See above.
          }
        }),
      );
      setPins(found);
    } catch (err) {
      setLoadError(readErrorMessage(err, t));
    } finally {
      setLoaded(true);
    }
    // Re-run when the language changes: each adapter names its own kinds,
    // so the answer is only in the language it was asked for.
  }, [i18n.language, t]);

  // Re-read on every focus, not just on mount: the "no accounts yet" route
  // below sends the user to the accounts screen to add one, and coming back is
  // exactly the moment the answer changed.
  useFocusEffect(
    useCallback(() => {
      void reload();
    }, [reload]),
  );

  // And whenever the chosen target moves. Disconnect deletes a sync-only
  // account row it pointed at, and it happens on this screen — which is
  // already focused, so the effect above never fires for it. Without this the list would go on
  // offering a row that is not there any more.
  useEffect(() => {
    void reload();
  }, [currentAccountId, reload]);

  /** Say a refusal once, out loud, and park focus on it so it stays
   *  re-readable. Both imperative, in the handler: setting the SAME refusal
   *  twice makes React bail out of the re-render, so an effect keyed on it
   *  never re-runs and a second press against the same dead server left the
   *  cursor standing where it was. One frame later, so the note has committed
   *  (and any dialog above it has gone) before focus moves. */
  const showError = useCallback(
    (message: string) => {
      setError(message);
      announce(message);
      requestAnimationFrame(() => focusOn(errorRef.current));
    },
    [announce, focusOn],
  );

  /** One group per adapter kind that can hold a dataset, in the host's order,
   *  keeping only the kinds the user actually has an account for.
   *
   *  The group label also rides into every row's accessible name, so the kind
   *  is spoken without a second stop — and it is the plugin's own name
   *  (translated when this build ships a translation for it), never a table in
   *  here. */
  const groups = useMemo(
    () =>
      syncKinds
        .map((kind) => ({
          id: kind.kind,
          label: kind.name,
          items: accounts.filter((a) => a.adapter_kind === kind.kind),
        }))
        .filter((group) => group.items.length > 0),
    [accounts, syncKinds],
  );

  const currentAccount =
    accounts.find((a) => a.id === currentAccountId) ?? null;
  // Chosen, and demonstrably not working. `active === null` is "not answered
  // yet" and claims nothing — the status arrives on its own round trip, and a
  // note that accused the target for one render would be worse than late.
  const currentBroken = currentAccount != null && active === false;

  const runSelect = useCallback(
    async (account: Account, passphrase?: string) => {
      let trust: HostKeyPreview | null = null;
      setError(null);
      setKeyMismatchId(null);
      setBusyId(account.id);
      // Say that the probe STARTED — see the component doc. On iOS this is
      // the ONLY signal there is: the row is one accessible element, so the
      // button's changed label is not spoken to anyone.
      announce(
        t('dialogs.settings.sync.targetUseBusy', {
          name: account.display_name,
        }),
      );
      try {
        // Where the target already holds a dataset this device is not on,
        // the next round merges this device's data with it, and the other
        // devices get it too: asked first in a native alert (Toni,
        // 2026-11-30: "Sync-Konto wechseln fragt", "Zusammenführen
        // erfragen"). Every way into a choice comes here, the return from
        // the fingerprint gesture included; only the passphrase follows a yes.
        // Mirrors the desktop.
        const question =
          passphrase == null
            ? joinDatasetQuestion(await previewSyncAccount(account.id), {
                mode: 'merge',
                account: account.display_name,
                when: (iso) => {
                  try {
                    return formatLongDateTime(new Date(iso), i18n.language);
                  } catch {
                    return iso;
                  }
                },
                t,
              })
            : null;
        if (question && !(await askNative(question, t('dialogs.confirm.cancel')))) return;
        await selectSyncAccount(account.id, passphrase);
        await onChanged();
        announce(
          t('dialogs.settings.sync.targetSelected', {
            name: account.display_name,
          }),
        );
        // The pressed button is gone — it said "sync through this" and the row
        // now says "this one holds it". Land on the status note, whose text has
        // just become the answer. One frame later, so the re-render the line
        // above triggered has committed and the note reads out its NEW text.
        requestAnimationFrame(() => focusOn(statusRef.current));
      } catch (err) {
        const code = syncErrorCode(err);
        if (needsFingerprint(code)) {
          // Not a dead end: adding an account never probes, so this is the
          // ordinary state of an SFTP account, and the §19.5 question is asked
          // right here. No error text on purpose: the question IS the message,
          // and a second assertive announcement fired underneath it would talk
          // over it. The sentence appears if the user declines — see
          // `cancelTrust`.
          try {
            trust = await previewSyncAccountHostKey(account.id);
          } catch (probe) {
            showError(messageForError(code === 'host_key_changed' ? err : probe));
          }
          // The confirmed key after all: whatever refused was not this.
          if (trust?.status.kind === 'unchanged') {
            trust = null;
            showError(messageForError(err));
          }
        } else {
          if (needsDatasetPassphrase(code, passphrase)) {
            setKeyMismatchId(account.id);
            setPassphraseDraft('');
          }
          showError(messageForError(err));
        }
      } finally {
        setBusyId(null);
      }
      if (trust != null) await trustRef.current(account, trust);
    },
    [announce, focusOn, i18n.language, onChanged, showError, t, messageForError],
  );

  const acceptTrust = useCallback(async (account: Account, preview: HostKeyPreview) => {
    try {
      await trustSftpHostKey(preview.host_port, preview.fingerprint);
    } catch (err) {
      showError(messageForError(err));
      return;
    }
    // The pin the user just confirmed is the one the row offers to drop —
    // re-read it before the select, so the section appears whether or not the
    // select that follows succeeds.
    await reload();
    await runSelect(account);
  }, [reload, runSelect, showError, messageForError]);

  /** Drop the pin, then say so and land on the status note — the pressed
   *  button is gone with the section it lived in. */
  const runForget = useCallback(async (hostPort: string) => {
    try {
      await forgetSftpHostKey(hostPort);
      await reload();
      announce(t('dialogs.settings.sync.sftpForgetPinDone'));
      requestAnimationFrame(() => focusOn(statusRef.current));
    } catch (err) {
      showError(messageForError(err));
    }
  }, [announce, focusOn, messageForError, reload, showError, t]);

  /** Dropping a pin is a security decision, so it is confirmed, natively,
   *  and the question NAMES the server it is about. */
  const askForget = useCallback(
    async (account: Account) => {
      const hostPort = pins[account.id]?.host_port;
      if (!hostPort) return;
      const yes = await askNative(
        {
          title: t('dialogs.settings.sync.sftpForgetPin'),
          message: t('dialogs.settings.sync.sftpForgetPinConfirm', { hostPort }),
          confirm: t('dialogs.settings.sync.sftpForgetPin'),
        },
        t('mobile.cancel'),
        true,
      );
      if (yes) await runForget(hostPort);
    },
    [pins, runForget, t],
  );

  const cancelTrust = useCallback((preview: HostKeyPreview) => {
    // Declining the fingerprint means the account still cannot hold the
    // dataset, and the dialog that said so is gone — so say it on the screen,
    // where it stays re-readable and next to the button that retries.
    //
    // ONE sentence, carrying both halves. It used to announce "Cancelled, the
    // pinned host key was left unchanged" and then move focus onto a note
    // reading "this server's fingerprint has not been confirmed" — two
    // different sentences racing, and the focus move reliably wins on iOS, so
    // the user never heard that the cancel took effect.
    showError(fingerprintDeclined(preview.status.kind === 'changed', t));
  }, [showError, t]);

  // The fingerprint question, natively (Toni, 2026-11-30); the account
  // picker and the connect form share it (`askHostKeyTrust`).
  const askTrust = useCallback(
    async (account: Account, preview: HostKeyPreview) => {
      if (await askHostKeyTrust(preview.host_port, preview, t)) {
        await acceptTrust(account, preview);
      } else {
        cancelTrust(preview);
      }
    },
    [acceptTrust, cancelTrust, t],
  );
  useEffect(() => {
    trustRef.current = askTrust;
  }, [askTrust]);

  // The accounts screen is a sibling route on the SAME settings stack as this
  // one, so the user lands where they add a target and comes straight back —
  // rather than this screen growing a second copy of the connect form.
  const openAccounts = useCallback(() => {
    navigation.navigate('Accounts');
  }, [navigation]);

  return (
    <>
      {/* Deliberately NOT a live region. Every change to this line is already
          spoken by an explicit announcement (the select below, the screen's
          Disconnect) and the screen's own status line above it is the live
          region this surface has. A second one would announce the same change
          twice, and would announce the empty→loaded transition on entry as if
          the target had just gone away. */}
      <Text ref={statusRef} style={styles.status} accessibilityRole="text">
        {currentBroken && currentAccount != null
          ? t('dialogs.settings.sync.targetStatusBroken', {
              name: currentAccount.display_name,
            })
          : currentAccount != null
            ? t('dialogs.settings.sync.targetStatusCurrent', {
                name: currentAccount.display_name,
              })
            : t('dialogs.settings.sync.targetStatusNone')}
      </Text>
      <Text style={styles.hint} accessibilityRole="text">
        {t('dialogs.settings.sync.targetIntro')}
      </Text>

      {/* Deliberately NOT a live region, exactly like the desktop twin: every
          refusal here is already announced imperatively by `showError`, which
          then lands focus on this node, and TalkBack would otherwise read the
          same sentence a second time. */}
      {error != null && (
        <Text ref={errorRef} style={styles.error} accessibilityRole="text">
          {error}
        </Text>
      )}

      {!loaded ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.accounts.loading')}
        </Text>
      ) : loadError != null ? (
        <Text style={styles.error} accessibilityRole="text">
          {t('dialogs.settings.sync.targetLoadFailed', { message: loadError })}
        </Text>
      ) : groups.length === 0 ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.sync.targetEmpty')}
        </Text>
      ) : (
        <View
          accessibilityRole="list"
          accessibilityLabel={t('dialogs.settings.sync.targetSelectorLabel')}
          style={styles.list}
        >
          {groups.map((group) => (
            <View key={group.id} style={styles.group}>
              <Text style={styles.groupLabel} accessibilityRole="header">
                {group.label}
              </Text>
              {group.items.map((account) => {
                const isCurrent = account.id === currentAccountId;
                const broken = isCurrent && currentBroken;
                const busy = busyId === account.id;
                // Any select in flight blocks every row, not just this one —
                // see the rotor action below.
                const blocked = busyId != null;
                const summary = !isCurrent
                  ? t('dialogs.settings.sync.targetOptionAvailable')
                  : broken
                    ? t('dialogs.settings.sync.targetOptionBroken')
                    : t('dialogs.settings.sync.targetOptionCurrent');
                // The row the dataset is already on carries no action — with
                // one exception: a chosen target the host did not come up on.
                // Pressing runs the same select, which either repairs the
                // state or SAYS what is wrong with it.
                const actionable = !isCurrent || broken;
                const useLabel = broken
                  ? t('dialogs.settings.sync.targetRetry', {
                      name: account.display_name,
                    })
                  : t('dialogs.settings.sync.targetUse', {
                      name: account.display_name,
                    });
                // The name the button carries WHILE the probe runs. It has to
                // change with the visible text: `accessibilityState.busy` has
                // no VoiceOver equivalent, so a static label left a
                // VoiceOver/TalkBack user hearing "Sync through Nextcloud NAS"
                // for the whole network round-trip and then a result out of
                // nowhere.
                const busyLabel = t('dialogs.settings.sync.targetUseBusy', {
                  name: account.display_name,
                });
                const pin = pins[account.id];
                return (
                  <View key={account.id} style={styles.rowGroup}>
                    <View
                      accessible
                      accessibilityRole="text"
                      // While a probe runs, the ROW says so. On iOS it is the
                      // only element a VoiceOver user can reach — the button
                      // inside it is not one — so leaving the row saying "does
                      // not hold the sync dataset" meant swiping back to it
                      // during a live network round trip and being told the
                      // state it is in the middle of leaving.
                      accessibilityLabel={
                        busy
                          ? busyLabel
                          : t('dialogs.settings.sync.targetOptionLabel', {
                              name: account.display_name,
                              kind: group.label,
                              summary,
                            })
                      }
                      // Withdrawn while anything is in flight, so the rotor
                      // does not offer an action that is about to be ignored.
                      accessibilityActions={
                        actionable && !blocked
                          ? [{ name: 'use', label: useLabel }]
                          : undefined
                      }
                      // Gate on ANY select being in flight, not just this row's,
                      // exactly like the `Pressable` below and the desktop
                      // twin. On iOS the row is one accessible element, so the
                      // button inside it is NOT a VoiceOver element and this
                      // rotor action is the only way a VoiceOver user can
                      // activate anything here — a per-row gate left the two
                      // concurrent `select_sync_account` calls that guard
                      // exists to prevent reachable by exactly those users.
                      onAccessibilityAction={(e) => {
                        if (e.nativeEvent.actionName === 'use' && !blocked) {
                          void runSelect(account);
                        }
                      }}
                      style={[styles.row, isCurrent && styles.rowCurrent]}
                    >
                      <View style={styles.rowText}>
                        <Text style={styles.accountName}>
                          {account.display_name}
                        </Text>
                        <Text style={styles.accountKind}>{group.label}</Text>
                        {/* The state marker a sighted user needs, and only on
                            the row that has something to say: every other row
                            already carries "Sync through …" next to it. Visible
                            only — the row's own accessible name ends in this
                            same state, and saying it twice is noise. */}
                        {isCurrent && (
                          <Text
                            style={styles.rowNote}
                            importantForAccessibility="no"
                          >
                            {t(
                              broken
                                ? 'dialogs.settings.sync.targetBrokenNote'
                                : 'dialogs.settings.sync.targetCurrentNote',
                              { name: account.display_name },
                            )}
                          </Text>
                        )}
                      </View>
                      {actionable && (
                        <Pressable
                          accessibilityRole="button"
                          accessibilityState={{ disabled: blocked, busy }}
                          accessibilityLabel={busy ? busyLabel : useLabel}
                          disabled={blocked}
                          onPress={() => void runSelect(account)}
                          style={({ pressed }) => [
                            styles.smallButton,
                            pressed && styles.pressed,
                          ]}
                        >
                          <Text style={styles.smallButtonText}>
                            {busy ? busyLabel : useLabel}
                          </Text>
                        </Pressable>
                      )}
                    </View>
                    {/* A SIBLING of the row for the same reason as the
                        fingerprint below. */}
                    {keyMismatchId === account.id && (
                      <View style={styles.pinBlock}>
                        <Text style={styles.rowNote} aria-hidden>
                          {t('dialogs.settings.sync.targetKeyPassphraseLabel')}
                        </Text>
                        <TextInput
                          value={passphraseDraft}
                          onChangeText={setPassphraseDraft}
                          secureTextEntry
                          autoCapitalize="none"
                          autoCorrect={false}
                          accessibilityLabel={t('dialogs.settings.sync.targetKeyPassphraseLabel')}
                          style={styles.input}
                        />
                        <Pressable
                          accessibilityRole="button"
                          accessibilityState={{
                            disabled: blocked || !passphraseDraft.trim(),
                            busy,
                          }}
                          accessibilityLabel={t('dialogs.settings.sync.targetKeyPassphraseUse', {
                            name: account.display_name,
                          })}
                          disabled={blocked || !passphraseDraft.trim()}
                          onPress={() => void runSelect(account, passphraseDraft.trim())}
                          style={({ pressed }) => [
                            styles.smallButton,
                            pressed && styles.pressed,
                          ]}
                        >
                          <Text style={styles.smallButtonText}>
                            {t('dialogs.settings.sync.targetKeyPassphraseUse', {
                              name: account.display_name,
                            })}
                          </Text>
                        </Pressable>
                      </View>
                    )}
                    {/* §19.5 — what this device confirmed about this
                        account's server, and the way back out of it.

                        A SIBLING of the row, not a child: the row is one
                        accessible element on iOS, so a fingerprint and a
                        button inside it would be unreachable to VoiceOver —
                        the same reason the row's own action is a rotor action
                        as well. Out here both are ordinary stops on both
                        platforms. */}
                    {pin?.fingerprint && (
                      <View style={styles.pinBlock}>
                        <Text style={styles.rowNote} accessibilityRole="text">
                          {t('dialogs.settings.sync.sftpPinCurrentWithValue', {
                            fingerprint: pin.fingerprint,
                          })}
                        </Text>
                        <Text style={styles.rowNote} accessibilityRole="text">
                          {t('dialogs.settings.sync.sftpPinHint')}
                        </Text>
                        <Pressable
                          accessibilityRole="button"
                          // Named after the SERVER: the button sits below a
                          // row it is not part of, and "Forget pin" alone does
                          // not say whose.
                          accessibilityLabel={`${t(
                            'dialogs.settings.sync.sftpForgetPin',
                          )}: ${pin.host_port ?? account.display_name}`}
                          onPress={() => void askForget(account)}
                          style={({ pressed }) => [
                            styles.smallButton,
                            pressed && styles.pressed,
                          ]}
                        >
                          <Text style={styles.smallButtonText}>
                            {t('dialogs.settings.sync.sftpForgetPin')}
                          </Text>
                        </Pressable>
                      </View>
                    )}
                  </View>
                );
              })}
            </View>
          ))}
        </View>
      )}

      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.settings.sync.targetAddAccount')}
        onPress={openAccounts}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
      >
        <Text style={styles.ghostButtonText}>
          {t('dialogs.settings.sync.targetAddAccount')}
        </Text>
      </Pressable>

    </>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    status: { fontSize: 16, color: c.textPrimary, fontWeight: '600' },
    hint: { fontSize: 13, color: c.textSecondary },
    list: { gap: 14 },
    group: { gap: 8 },
    groupLabel: { fontSize: 15, fontWeight: '700', color: c.textLabel },
    // A column, not the accounts screen's row: the action here is named after
    // the account ("Sync through Nextcloud NAS"), and a long name beside the
    // text would squeeze the button into a wrapping sliver on a phone.
    row: {
      gap: 10,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowCurrent: { borderColor: c.accent },
    rowText: { gap: 2 },
    accountName: { fontSize: 18, color: c.textPrimary, fontWeight: '600' },
    accountKind: { fontSize: 14, color: c.textSecondary },
    rowNote: { fontSize: 13, color: c.textSecondary },
    rowGroup: { gap: 8 },
    pinBlock: { gap: 8, paddingHorizontal: 16 },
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
    smallButton: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
      alignItems: 'center',
    },
    smallButtonText: { fontSize: 15, fontWeight: '600', color: c.accent },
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
    pressed: { opacity: 0.7 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
