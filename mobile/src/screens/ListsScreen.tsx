import { useNavigation } from '@react-navigation/native';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { containerColor, inSourceOrder, labelsLookup, writeErrorMessage } from '@aperio/shared';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  ScrollView,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  View,
} from 'react-native';

import type { TaskList } from '@aperio/shared';

import { listAccounts, type AccountRow } from '../api/accounts';
import { createTaskList } from '../api/client';
import { useCacheReload } from '../state/cacheObserver';
import { useTaskStore } from '../state/taskStoreContext';
import { refreshBannerKey, useRefreshErrors } from '../state/useRefreshErrors';
import { useShow } from '../state/visibility';
import { useTheme, useThemedStyles, type ThemeColors } from '../theme';

// Task-list catalog: read the lists, toggle which are shown (the selection Set +
// reconciler), and create a top-level local list. A "Manage" entry opens the
// ListEditor modal: local lists can be reparented / have their sections managed
// / recoloured / be deleted; external lists are provider-managed, so on mobile
// only their SECTION management routes through (reparent + delete + recolour a
// LIST are local-only) — hence external lists get "Manage" only when their
// adapter reports manageable_sections. Each row shows the list's colour
// as a real swatch for sighted users (name rides the accessible label). List
// rename is a container name-override (deferred with the overrides system).

export default function ListsScreen() {
  const { t } = useTranslation();
  // Per-account refresh-error surface (silent-staleness warning banner).
  const { errorsByAccount } = useRefreshErrors();
  const bannerKey = refreshBannerKey([...errorsByAccount.values()]);
  const navigation = useNavigation();
  // The stack draws a back chevron, but it isn't reachable by swiping with
  // VoiceOver — so the way out of the catalogue is a real element too.
  // EXPERIMENT: no custom header-left, so the NATIVE back button can show
  // itself — the open question being whether it appears on one route into
  // this screen and not the other, or stays away on both. Revert to put
  // the custom button back.
  //
  // Safe to try: VoiceOver's two-finger scrub already leaves this screen
  // (UIKit answers `accessibilityPerformEscape` on a navigation
  // controller), so there is a way out with or without a button.
  const { taskLists, selectedTaskListIds, refreshTaskLists, colorLabels } = useTaskStore();
  const show = useShow();
  const labelsById = useMemo(() => labelsLookup(colorLabels), [colorLabels]);
  const styles = useThemedStyles(makeStyles);
  const { colors } = useTheme();

  const [newName, setNewName] = useState('');
  const [error, setError] = useState<string | null>(null);

  const rowTags = useRef<Record<string, number | null>>({});
  const pendingFocusId = useRef<string | null>(null);

  // Each list's account: a row names it (a local list reads as "On this
  // device"), and the lists stand by account.
  const [accounts, setAccounts] = useState<AccountRow[]>([]);
  useEffect(() => {
    let cancelled = false;
    void listAccounts()
      .then((list) => {
        if (!cancelled) setAccounts(list);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  const accountNames = useMemo(
    () => new Map(accounts.map((account) => [account.id, account.display_name])),
    [accounts],
  );
  const ordered = useMemo(() => inSourceOrder(accounts, taskLists), [accounts, taskLists]);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  // After a create, move screen-reader focus to the new row once the refreshed
  // catalog re-renders.
  useEffect(() => {
    if (pendingFocusId.current == null) return;
    const id = pendingFocusId.current;
    pendingFocusId.current = null;
    const tag = rowTags.current[id];
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, [taskLists]);

  // Live-update the list catalog when an external task-cache refresh lands (the
  // root observer already announced it politely). Reuses the store's own
  // catalog reload; fire-and-forget so the hook's reload stays `() => void`.
  const reloadLists = useCallback(() => {
    void refreshTaskLists().catch(() => {});
  }, [refreshTaskLists]);
  useCacheReload('tasks', reloadLists);

  const addList = useCallback(async () => {
    const name = newName.trim();
    if (name.length === 0) return;
    setError(null);
    try {
      const created = await createTaskList(name);
      setNewName('');
      await refreshTaskLists();
      pendingFocusId.current = created.id;
      announce(t('mobile.listAdded', { name }));
    } catch (err) {
      const message = writeErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    }
  }, [announce, newName, refreshTaskLists, t]);

  // A native `switch`-role control (below): VoiceOver/TalkBack announce the new
  // on/off state as part of the toggle itself — reliably, unlike the
  // announceForAccessibility that used to sit here and was being dropped (the
  // user heard no feedback). So no manual announce is needed.
  const onToggle = useCallback(
    ({ id }: TaskList) => show('tasks', [id], !selectedTaskListIds.has(id)),
    [selectedTaskListIds, show],
  );

  return (
    <View style={styles.screen}>
      <View style={styles.form}>
        <TextInput
          style={styles.input}
          value={newName}
          onChangeText={setNewName}
          placeholder={t('mobile.newListPlaceholder')}
          accessibilityLabel={t('mobile.newListLabel')}
          returnKeyType="done"
          onSubmitEditing={() => void addList()}
        />
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('mobile.newListLabel')}
          onPress={() => void addList()}
          style={({ pressed }) => [styles.button, pressed && styles.buttonPressed]}
        >
          <Text style={styles.buttonText}>{t('mobile.newListLabel')}</Text>
        </Pressable>
      </View>

      {bannerKey != null && (
        <Text style={styles.refreshWarning} accessibilityRole="text">
          {t(bannerKey)}
        </Text>
      )}
      {error != null && (
        <Text style={styles.error} accessibilityRole="text">
          {error}
        </Text>
      )}

      {taskLists.length === 0 ? (
        <Text style={styles.muted}>{t('mobile.noLists')}</Text>
      ) : (
        <ScrollView
          accessibilityRole="list"
          contentContainerStyle={styles.list}
          keyboardShouldPersistTaps="handled"
        >
          {ordered.map((list) => {
            const selected = selectedTaskListIds.has(list.id);
            // Every list is manageable now (the editor gates each control): a
            // local list reparents / deletes / binds colour+name on its own row;
            // an external list can be recoloured + renamed (host-local override /
            // provider rename) and its sections managed when the adapter allows.
            // The list's colour: a swatch for sighted users, and the name of its
            // label on the accessible name, so colour isn't the only signal.
            const { hex, labelName } = containerColor(list, labelsById);
            const label = labelName
              ? `${list.name}${t('mobile.colorLabelSuffix', { name: labelName })}`
              : list.name;
            const accountName =
              list.account_id === 'local'
                ? t('sidebar.localAccount')
                : (accountNames.get(list.account_id) ?? list.account_id);
            const fullLabel = `${label}${t('mobile.accountSuffix', { name: accountName })}`;
            return (
              <View key={list.id} style={styles.row}>
                <Pressable
                  ref={(node) => {
                    rowTags.current[list.id] = node ? (findNodeHandle(node) ?? null) : null;
                  }}
                  accessible
                  accessibilityRole="switch"
                  accessibilityState={{ checked: selected }}
                  accessibilityLabel={fullLabel}
                  accessibilityHint={t('mobile.visibilityRowHint')}
                  accessibilityActions={[
                    { name: 'manage', label: t('mobile.manageList') },
                  ]}
                  onAccessibilityAction={(e) => {
                    if (e.nativeEvent.actionName === 'manage') {
                      navigation.navigate('ListEditor', { listId: list.id });
                    }
                  }}
                  onPress={() => onToggle(list)}
                  style={({ pressed }) => [styles.rowToggle, pressed && styles.rowPressed]}
                >
                  {hex != null && (
                    <View
                      accessible={false}
                      importantForAccessibility="no"
                      style={[styles.colorDot, { backgroundColor: hex }]}
                    />
                  )}
                  <View style={styles.rowText} importantForAccessibility="no">
                    <Text style={styles.listName} importantForAccessibility="no">
                      {list.name}
                    </Text>
                    <Text style={styles.listAccount} importantForAccessibility="no">
                      {accountName}
                    </Text>
                  </View>
                  {/* Visual only — the Pressable owns the toggle + the switch
                      a11y trait; hidden from the reader (matches SwitchRow). */}
                  <View pointerEvents="none">
                    <Switch
                      value={selected}
                      trackColor={{ false: colors.border, true: colors.accent }}
                      importantForAccessibility="no"
                      accessibilityElementsHidden
                    />
                  </View>
                </Pressable>
                {/* Sighted-only twin of the row's Manage action: the same
                    tap target it always was, taken out of the reader's tree so
                    the row stays ONE element instead of two. */}
                <Pressable
                  accessibilityElementsHidden
                  importantForAccessibility="no-hide-descendants"
                  onPress={() => navigation.navigate('ListEditor', { listId: list.id })}
                  style={({ pressed }) => [styles.manageButton, pressed && styles.rowPressed]}
                >
                  <Text style={styles.manageButtonText}>{t('mobile.manageList')}</Text>
                </Pressable>
              </View>
            );
          })}
        </ScrollView>
      )}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    form: { flexDirection: 'row', gap: 10, padding: 16, alignItems: 'center' },
    input: {
      flex: 1,
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    button: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonPressed: { backgroundColor: c.accentPressed },
    buttonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    list: { gap: 12, padding: 16 },
    row: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingVertical: 6,
      paddingHorizontal: 10,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowToggle: {
      flex: 1,
      flexDirection: 'row',
      alignItems: 'center',
      gap: 14,
      paddingVertical: 10,
      paddingHorizontal: 6,
    },
    rowPressed: { backgroundColor: c.surfacePressed },
    manageButton: {
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 8,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    manageButtonText: { fontSize: 15, fontWeight: '600', color: c.accent },
    // The list's colour (sighted users); subtle border keeps light colours
    // visible on the card. Matches the task/event row dot.
    colorDot: {
      width: 12,
      height: 12,
      borderRadius: 6,
      borderWidth: 1,
      borderColor: c.borderOverlay,
    },
    rowText: { flex: 1 },
    listName: { fontSize: 18, color: c.textPrimary },
    listAccount: { fontSize: 13, color: c.textSecondary, marginTop: 2 },
    muted: { fontSize: 15, color: c.textSecondary, padding: 16 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger, paddingHorizontal: 16 },
    refreshWarning: {
      fontSize: 14,
      fontWeight: '600',
      color: c.danger,
      backgroundColor: c.dangerBg,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      borderRadius: 8,
      marginHorizontal: 16,
      marginBottom: 6,
      paddingHorizontal: 10,
      paddingVertical: 8,
    },
  });
