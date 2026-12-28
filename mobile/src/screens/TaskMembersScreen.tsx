import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { inOrder, readErrorMessage, writeErrorMessage, writeNeverLanded } from '@aperio/shared';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInputInstance,
} from 'react-native';

import type { MemberRight, TaskListShare, TaskUser } from '@aperio/shared';

import {
  taskAddMember,
  taskListShares,
  taskRemoveMember,
  taskSearchUsers,
  taskSetMemberRight,
} from '../api/client';
import { RadioGroup } from '../components/RadioGroup';
import type { RootStackScreenProps } from '../navigation/types';
import { useTaskStore } from '../state/taskStoreContext';
import { useThemedStyles, type ThemeColors } from '../theme';
import { sayAfterFocusMove, showSaid } from '../a11y/said';
import { SaidText } from '../components/SaidText';

// Manage one task list's membership / sharing (DESIGN §9.7) — the mobile twin of
// the desktop TaskMembersDialog. Reachable only for lists whose adapter declares
// `manageable` (gated by the caller in the list editor). List the current shares
// with their right + pending state, add/invite people, remove them, change
// roles.
//
// The add control follows the adapter's `member_add_by`:
//   - `search` (Vikunja): debounced directory search → tap a hit to add.
//   - `email` (Todoist): type an email + Invite (pending until accepted; no
//     directory, no roles).
//
// Screen-reader-first: a labelled add field, a never-silent search status live
// region, each share its own row with an accessible permission RadioGroup +
// Remove, and every mutation announces its result.

const RIGHTS: MemberRight[] = ['read', 'write', 'admin'];

export default function TaskMembersScreen({
  route,
  navigation,
}: RootStackScreenProps<'TaskMembers'>) {
  const { listId, listName } = route.params;
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { taskLists } = useTaskStore();

  // The list's name + capabilities come from the store (kept current); the param
  // name seeds the header before the store resolves.
  const list = taskLists.find((l) => l.id === listId);
  const name = list?.name ?? listName;
  const addByEmail = list?.task_capabilities?.member_add_by === 'email';

  const [shares, setShares] = useState<TaskListShare[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<TaskUser[]>([]);
  // Search lifecycle so the results area is never silent: idle (query too short)
  // → loading → done | error.
  const [searchState, setSearchState] = useState<'idle' | 'loading' | 'done' | 'error'>(
    'idle',
  );
  /** The query the last answer was for. */
  const [searchedFor, setSearchedFor] = useState('');
  const [searchError, setSearchError] = useState('');
  const [busy, setBusy] = useState(false);
  // The rights chosen one after the other, and a removal after them, reach the
  // provider in that order.
  const [inTurn] = useState(inOrder);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  useEffect(() => {
    navigation.setOptions({ title: t('dialogs.taskMembers.title', { list: name }) });
  }, [navigation, name, t]);

  // `quiet` reads without the loading line, so the rows and the focus stay.
  // The rows read, or `null` where the read failed.
  const reload = useCallback(
    async (quiet = false): Promise<TaskListShare[] | null> => {
      if (!quiet) setLoading(true);
      try {
        const rows = await taskListShares(listId);
        setShares(rows);
        setError(null);
        return rows;
      } catch (err) {
        showSaid(setError, readErrorMessage(err, t));
        return null;
      } finally {
        if (!quiet) setLoading(false);
      }
    },
    [listId, t],
  );

  // The add field is always there: where a write took the pressed control
  // away, the screen reader's focus goes to it, as on the desktop.
  const inputRef = useRef<TextInputInstance>(null);
  // `said`: a sentence to say once the field is focused, queued behind its
  // read-out (VoiceOver; TalkBack hears the error line's live region).
  const focusAddField = useCallback((said?: string) => {
    // After the render that took the control away.
    requestAnimationFrame(() => {
      const tag = findNodeHandle(inputRef.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
      if (said != null) sayAfterFocusMove(said);
    });
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  // Debounced directory search (≥ 2 chars). Skipped entirely when the adapter
  // invites by email — there's no directory to query.
  useEffect(() => {
    if (addByEmail) return;
    const q = query.trim();
    if (q.length < 2) {
      setResults([]);
      setSearchState('idle');
      return;
    }
    let cancelled = false;
    setSearchState('loading');
    const handle = setTimeout(() => {
      void taskSearchUsers(listId, q)
        .then((r) => {
          if (cancelled) return;
          setResults(r);
          setSearchedFor(q);
          setSearchState('done');
        })
        .catch((err) => {
          if (cancelled) return;
          setResults([]);
          setSearchError(readErrorMessage(err, t));
          setSearchedFor(q);
          setSearchState('error');
        });
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(handle);
    };
  }, [listId, query, addByEmail, t]);

  // `gone`: whether the rows read after a failed write took the pressed
  // control away (a removal or an add that landed after all).
  const run = useCallback(
    async (fn: () => Promise<void>, gone?: (rows: TaskListShare[]) => boolean) => {
      setBusy(true);
      try {
        await fn();
        await reload();
      } catch (err) {
        // One that may have landed reads the members again first, as they now
        // stand, quietly, so the rows that stay keep the focus (review rounds
        // 21 and 22 of #128); its sentence comes after, since a read clears
        // the one before.
        const rows = writeNeverLanded(err) ? null : await reload(true);
        const message = writeErrorMessage(err, t);
        if (rows && gone?.(rows)) {
          // Said after the focus move, which would cut it off.
          setError(message);
          focusAddField(message);
        } else {
          showSaid(setError, message);
        }
      } finally {
        setBusy(false);
      }
    },
    [reload, t, focusAddField],
  );

  const add = (user: TaskUser) =>
    void run(
      async () => {
        // Default new members to write; the permission picker can adjust it.
        await inTurn(() => taskAddMember(listId, user.id, 'write'));
        announce(t('dialogs.taskMembers.added', { name: user.name }));
        setQuery('');
        setResults([]);
      },
      // A member now: no longer among the results.
      (rows) => rows.some((r) => r.user.id === user.id),
    );

  // Email-invite path (Todoist): the typed text IS the member ref; there are no
  // roles, so `right` is null.
  const invite = () =>
    void run(async () => {
      const email = query.trim();
      if (!email) return;
      await inTurn(() => taskAddMember(listId, email, null));
      announce(t('dialogs.taskMembers.added', { name: email }));
      setQuery('');
    });

  const remove = (share: TaskListShare) =>
    void run(
      async () => {
        await inTurn(() => taskRemoveMember(listId, share.user.id));
        announce(t('dialogs.taskMembers.removed', { name: share.user.name }));
      },
      (rows) => !rows.some((r) => r.user.id === share.user.id),
    );

  const changeRight = (share: TaskListShare, right: MemberRight) => {
    if (busy || share.right === right) return;
    const prev = share.right;
    // Optimistic in place: update just this row's right so the picker keeps its
    // value + focus. Revert only on a failure that surely never landed; any
    // other reads the members again, quietly (no loading line, which would
    // rebuild the rows and snap focus away — the desktop hit exactly this NVDA
    // bug), as they now stand (review round 21 of #128).
    setShares((rows) =>
      rows.map((r) => (r.user.id === share.user.id ? { ...r, right } : r)),
    );
    void inTurn(() => taskSetMemberRight(listId, share.user.id, right))
      .then(() =>
        announce(t('dialogs.taskMembers.rightChanged', { name: share.user.name })),
      )
      .catch(async (err) => {
        if (writeNeverLanded(err)) {
          setShares((rows) =>
            rows.map((r) =>
              // Not where another was chosen since.
              r.user.id === share.user.id && r.right === right ? { ...r, right: prev } : r,
            ),
          );
        } else {
          await reload(true);
        }
        showSaid(setError, writeErrorMessage(err, t));
      });
  };

  const existingIds = useMemo(() => new Set(shares.map((s) => s.user.id)), [shares]);
  // Directory matches not already on the list — the actually-addable set.
  const addable = results.filter((u) => !existingIds.has(u.id));

  // Single status line for the search area (search-mode adapters only). Never
  // silent: loading, failure, no-match (with the Vikunja exact-username caveat),
  // and the all-already-members case.
  // What the line may say: an answer only for the query it was searched for.
  // A query typed since, or emptied by an add, reads as searching until its
  // own answer is there (else VoiceOver said a stale "no matches").
  const typed = query.trim();
  const shownState =
    typed.length < 2
      ? 'idle'
      : (searchState === 'done' || searchState === 'error') && searchedFor !== typed
        ? 'loading'
        : searchState;
  let searchStatus = '';
  let searchStatusError = false;
  if (!addByEmail) {
    if (shownState === 'loading') {
      searchStatus = t('dialogs.taskMembers.searching');
    } else if (shownState === 'error') {
      searchStatus = t('dialogs.taskMembers.searchError', { error: searchError });
      searchStatusError = true;
    } else if (shownState === 'done') {
      if (results.length === 0) {
        searchStatus = t('dialogs.taskMembers.noResults', { query: query.trim() });
      } else if (addable.length === 0) {
        searchStatus = t('dialogs.taskMembers.allAlreadyMembers');
      } else {
        searchStatus = t('dialogs.taskMembers.searchResults', { count: addable.length });
      }
    }
  }

  return (
    <ScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
    >
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {loading ? (
        <Text style={styles.muted} accessibilityLiveRegion="polite">
          {t('dialogs.taskMembers.loading')}
        </Text>
      ) : shares.length === 0 ? (
        <Text style={styles.muted} accessibilityRole="text">
          {t('dialogs.taskMembers.empty')}
        </Text>
      ) : (
        <View accessibilityRole="list" style={styles.list}>
          {shares.map((s) => (
            <View key={s.user.id} style={styles.shareRow}>
              <Text style={styles.shareName} accessibilityRole="text">
                {s.user.name}
                {s.pending ? ` · ${t('dialogs.taskMembers.pending')}` : ''}
              </Text>
              {s.right !== null && (
                <RadioGroup<MemberRight>
                  label={t('dialogs.taskMembers.rightFor', { name: s.user.name })}
                  value={s.right}
                  options={RIGHTS.map((r) => ({
                    value: r,
                    label: t(`dialogs.taskMembers.right.${r}`),
                  }))}
                  onChange={(r) => changeRight(s, r)}
                  disabled={busy}
                />
              )}
              <Pressable
                accessibilityRole="button"
                accessibilityState={{ disabled: busy }}
                accessibilityLabel={`${t('dialogs.taskMembers.remove')}: ${s.user.name}`}
                disabled={busy}
                onPress={() => remove(s)}
                style={({ pressed }) => [styles.removeButton, pressed && styles.pressed]}
              >
                <Text style={styles.removeButtonText} importantForAccessibility="no">
                  {t('dialogs.taskMembers.remove')}
                </Text>
              </Pressable>
            </View>
          ))}
        </View>
      )}

      <View style={styles.addSection}>
        <Text style={styles.label} aria-hidden>{t('dialogs.taskMembers.addLabel')}</Text>
        <View style={styles.addRow}>
          <TextInput
            ref={inputRef}
            style={styles.input}
            value={query}
            onChangeText={setQuery}
            placeholder={t(
              addByEmail
                ? 'dialogs.taskMembers.emailPlaceholder'
                : 'dialogs.taskMembers.searchPlaceholder',
            )}
            accessibilityLabel={t('dialogs.taskMembers.addLabel')}
            autoCapitalize="none"
            autoCorrect={false}
            keyboardType={addByEmail ? 'email-address' : 'default'}
            returnKeyType={addByEmail ? 'done' : 'search'}
            onSubmitEditing={addByEmail ? () => invite() : undefined}
          />
          {addByEmail && (
            <Pressable
              accessibilityRole="button"
              accessibilityState={{ disabled: busy || query.trim().length === 0 }}
              accessibilityLabel={t('dialogs.taskMembers.invite')}
              disabled={busy || query.trim().length === 0}
              onPress={() => invite()}
              style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
            >
              <Text style={styles.addButtonText}>{t('dialogs.taskMembers.invite')}</Text>
            </Pressable>
          )}
        </View>

        {/* Search-mode: a never-silent status line + the addable results. */}
        {!addByEmail && (
          <>
            {searchStatus !== '' && (
              <SaidText
                style={searchStatusError ? styles.error : styles.muted}
                sayFirst
                quiet={shownState === 'loading'}
              >
                {searchStatus}
              </SaidText>
            )}
            {addable.length > 0 && (
              <View accessibilityRole="list" style={styles.list}>
                {addable.map((u) => (
                  <Pressable
                    key={u.id}
                    accessibilityRole="button"
                    accessibilityState={{ disabled: busy }}
                    accessibilityLabel={u.email ? `${u.name} · ${u.email}` : u.name}
                    disabled={busy}
                    onPress={() => add(u)}
                    style={({ pressed }) => [styles.resultButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.resultText} importantForAccessibility="no">
                      {u.email ? `${u.name} · ${u.email}` : u.name}
                    </Text>
                  </Pressable>
                ))}
              </View>
            )}
          </>
        )}
      </View>
    </ScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 16 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    muted: { fontSize: 15, color: c.textSecondary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    list: { gap: 10 },
    shareRow: {
      gap: 10,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    shareName: { fontSize: 17, fontWeight: '600', color: c.textPrimary },
    addSection: { gap: 10 },
    addRow: { flexDirection: 'row', gap: 10, alignItems: 'center' },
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
    addButton: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      backgroundColor: c.accent,
    },
    addButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    resultButton: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    resultText: { fontSize: 16, color: c.link, fontWeight: '600' },
    removeButton: {
      alignSelf: 'flex-start',
      paddingVertical: 8,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
    },
    removeButtonText: { fontSize: 14, fontWeight: '600', color: c.danger },
    pressed: { opacity: 0.7 },
  });
