import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Alert,
  Pressable,
  RefreshControl,
  SectionList,
  type SectionListData,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';

import {
  type ContactList,
  Contact,
  contactBooks,
  ContactsSyncStatus,
  deleteContact as apiDeleteContact,
  foundContacts,
  getContactsSyncStatus,
  listContactLists,
  ShownBook,
} from '../api/contacts';
import {
  deletedOrWaiting,
  lastingKey,
  OpenQuestion,
  pendingSuffix,
  primaryChannelValue,
  readErrorMessage,
  say,
  writeErrorMessage,
} from '@aperio/shared';

import { expandedA11y } from '../a11y/roles';
import type { RootStackScreenProps } from '../navigation/types';
import { useCacheReload } from '../state/cacheObserver';
import { useContactVisibility } from '../state/contactVisibility';
import { usePullRefresh } from '../state/usePullRefresh';
import { MagicTapView } from '../components/MagicTapView';
import { PendingGlyph } from '../components/PendingGlyph';
import { useThemedStyles, type ThemeColors } from '../theme';
import { SaidText } from '../components/SaidText';

// Accessible address-book view — a linear, screen-reader-first list of every
// contact across all address books (local + external providers), grouped under
// each book's name, with create / edit / delete. Browsing lists the loaded
// contacts grouped by book; searching runs a real cross-account Host search
// (local FTS + each provider's search, incl. directories like the GAL) so a hit
// in an account whose page wasn't loaded — or a directory-only contact — still
// surfaces. Contacts read/write through the Host's on-device adapters; they are
// NOT on the sync event log.

const SEARCH_DEBOUNCE_MS = 250;

export default function ContactsScreen({
  navigation,
}: RootStackScreenProps<'Contacts'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);

  const [books, setBooks] = useState<ShownBook[]>([]);
  /** Every address book, a hidden one too. */
  const [allBooks, setAllBooks] = useState<ContactList[]>([]);
  // Local device books never sync, so for an all-local setup the manual sync + the
  // last-synced line are meaningless and hidden.
  const hasSyncable = allBooks.some((book) => book.account_id !== 'local');
  const [loading, setLoading] = useState(true);
  const hasLoadedRef = useRef(false);
  const [error, setError] = useState<string | null>(null);
  // A failed delete's line, apart from a load's: a load clears only its own,
  // so the refresh after the write leaves it. It goes with the next delete
  // that works or the screen's return from elsewhere (the editor), where the
  // person acted again. Mirrors CalendarDayList.
  const [writeError, setWriteError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  // Native pull-to-refresh — manual sync + external-cache warm; the list reloads
  // via useCacheReload('contacts') below.
  const { refreshing, onRefresh } = usePullRefresh();
  // Contact-sync status (for the browse-surface "Sync now" + last-synced line —
  // the desktop surfaces a manual refresh here, not only in Settings).
  const [syncStatus, setSyncStatus] = useState<ContactsSyncStatus | null>(null);
  /** What was found for `query`; `null` before any search. A query typed since
   *  reads as pending: its old answer named the old query (VoiceOver said a
   *  stale "none"). `error` says why nothing was, where it could not look. */
  const [found, setFound] = useState<{
    query: string;
    books: ShownBook[];
    error: string | null;
  } | null>(null);
  // Bumped to re-run an active search after a mutation (delete) or on focus
  // (the editor returned) — the search effect keys on it, so the overlay never
  // shows a stale/deleted row.
  const [refreshNonce, setRefreshNonce] = useState(0);

  const trimmedQuery = query.trim();
  const searching = trimmedQuery.length > 0;

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  // Per-device address-book visibility — the user can hide books from browse +
  // search (toggled on the Manage-address-books screen).
  const { hidden: hiddenBooks, known: hiddenKnown } = useContactVisibility();
  const hidden = useMemo(() => [...hiddenBooks], [hiddenBooks]);

  // Debounced cross-account Host search. Empty query → clear results + browse
  // the loaded books.
  const [question] = useState(() => new OpenQuestion());
  useEffect(() => {
    question.about(trimmedQuery || null);
    if (trimmedQuery === '') {
      setFound(null);
      return;
    }
    const handle = setTimeout(() => {
      const counts = question.ask();
      void (async () => {
        try {
          const hits = await foundContacts(trimmedQuery, hidden);
          if (counts()) setFound({ query: trimmedQuery, books: hits, error: null });
        } catch (err) {
          if (!counts()) return;
          const message = readErrorMessage(err, t);
          setFound({ query: trimmedQuery, books: [], error: message });
          announce(t('mobile.error', { message }));
        }
      })();
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(handle);
  }, [announce, hidden, trimmedQuery, refreshNonce, question, t]);

  const [browsing] = useState(() => new OpenQuestion());
  const load = useCallback(async () => {
    // A hidden directory may be large, and is nothing to read.
    if (!hiddenKnown) return;
    browsing.about(JSON.stringify(hidden));
    // A read that took longer must not bring back what was hidden since.
    const counts = browsing.ask();
    // Only the first load blanks the list, as in the agenda: a later one — a
    // focus return, the read after a failed delete, a cache refresh — keeps
    // the rows on screen, and with them the person's place and focus.
    if (!hasLoadedRef.current) setLoading(true);
    setError(null);
    try {
      const [shown, all] = await Promise.all([contactBooks(hidden), listContactLists()]);
      if (!counts()) return;
      setBooks(shown);
      setAllBooks(all);
      hasLoadedRef.current = true;
    } catch (err) {
      if (!counts()) return;
      const message = readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    }
    setLoading(false);
  }, [announce, browsing, hidden, hiddenKnown, t]);

  // Reload on mount + whenever the screen regains focus (after the editor). On
  // focus also re-run any active search so an edit made in the editor is
  // reflected in the overlay, not just the browse groups.
  useEffect(() => {
    const onFocus = () => {
      setWriteError(null);
      void load();
      setRefreshNonce((n) => n + 1);
      void getContactsSyncStatus().then(setSyncStatus).catch(() => {});
    };
    const unsubscribe = navigation.addListener('focus', onFocus);
    void load();
    void getContactsSyncStatus().then(setSyncStatus).catch(() => {});
    return unsubscribe;
  }, [navigation, load]);

  const lastSynced = useMemo(() => {
    if (!syncStatus?.last_synced_at) return t('dialogs.settings.contacts.neverSynced');
    const d = new Date(syncStatus.last_synced_at);
    if (Number.isNaN(d.getTime())) return t('dialogs.settings.contacts.neverSynced');
    const fmt = new Intl.DateTimeFormat(i18n.language, {
      dateStyle: 'long',
      timeStyle: 'short',
    });
    return t('dialogs.settings.contacts.lastSynced', { time: fmt.format(d) });
  }, [syncStatus?.last_synced_at, i18n.language, t]);

  // Live-update the browse groups while focused when an external contact-cache
  // refresh lands. A background contacts sync (or a cache warm) can stream MANY
  // cache-update events; debounce so the big (GAL-sized) list reloads once per
  // burst instead of re-fetching + re-rendering on every event.
  const reloadTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const reloadFromCache = useCallback(() => {
    if (reloadTimer.current != null) clearTimeout(reloadTimer.current);
    reloadTimer.current = setTimeout(() => {
      reloadTimer.current = null;
      void load();
      // An active search too: it may have had this very book read.
      setRefreshNonce((n) => n + 1);
    }, 250);
  }, [load]);
  useEffect(
    () => () => {
      if (reloadTimer.current != null) clearTimeout(reloadTimer.current);
    },
    [],
  );
  useCacheReload('contacts', reloadFromCache);

  // A new contact goes to the first book shown that can be written to, or else to a
  // hidden one.
  const writable = (book: { read_only: boolean }) => !book.read_only;
  const writableListId = (books.find(writable) ?? allBooks.find(writable))?.id ?? null;

  const addContact = useCallback(() => {
    if (writableListId == null) return;
    navigation.navigate('ContactEditor', {
      contactId: null,
      listId: writableListId,
    });
  }, [navigation, writableListId]);

  const editContact = useCallback(
    (c: Contact) =>
      navigation.navigate('ContactEditor', {
        contactId: c.id,
        listId: c.list_id,
      }),
    [navigation],
  );

  const removeContact = useCallback(
    (c: Contact) => {
      Alert.alert(
        t('dialogs.contact.deleteTitle'),
        t('dialogs.contact.deleteMessage', { name: c.display_name }),
        [
          { text: t('mobile.cancel'), style: 'cancel' },
          {
            text: t('dialogs.contact.delete'),
            style: 'destructive',
            onPress: () => {
              void (async () => {
                try {
                  const shown = await apiDeleteContact(c.id, c.list_id);
                  setWriteError(null);
                  const said = t('dialogs.contact.deleted', { name: c.display_name });
                  announce(await deletedOrWaiting(said, shown, t));
                  await load();
                  // Re-run any active search so the deleted row leaves the
                  // overlay (load() only refreshes the browse groups).
                  setRefreshNonce((n) => n + 1);
                } catch (err) {
                  // A delete whose answer was lost may have landed: the list
                  // and any search read again, as on the desktop (277).
                  const message = writeErrorMessage(err, t);
                  setWriteError(message);
                  void load();
                  setRefreshNonce((n) => n + 1);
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

  /** Subtitle: a group's member count, else organization / first email / phone —
   *  context without bloat. */
  const subtitle = (c: Contact): string => {
    // A distribution list (group) carries `members`; show its size (a group has
    // no organization/email/phone), so the row reads as a group + its count.
    if (c.members != null) {
      return t('dialogs.contact.memberCount', { count: c.members.length });
    }
    return (
      c.organization ??
      primaryChannelValue(c.emails) ??
      primaryChannelValue(c.phone_numbers) ??
      ''
    );
  };

  const shownBooks = searching && found ? found.books : books;
  const total = shownBooks.reduce((n, book) => n + book.contacts.length, 0);
  // Search is in flight until the debounced call resolves.
  const searchPending = searching && found?.query !== trimmedQuery;
  const searchError = searching && !searchPending ? (found?.error ?? null) : null;

  // Address books are collapsible and COLLAPSED BY DEFAULT (browse): you get a
  // compact list of book headers and expand only the one you want, so a giant
  // external directory doesn't bury the small personal books in the scroll view
  // (and the headings rotor reaches every book). Session-local; search always
  // shows its results expanded.
  const [expandedBooks, setExpandedBooks] = useState<Set<string>>(new Set());
  const toggleBook = useCallback((id: string) => {
    setExpandedBooks((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  // SectionList feed: one section per address book. A VIRTUALIZED list (cells
  // recycled) so an expanded directory with thousands of contacts (an EWS global
  // address list) scrolls smoothly; a collapsed section carries empty data so
  // only its header renders.
  const sections = useMemo<
    SectionListData<Contact, { book: ShownBook; collapsed: boolean }>[]
  >(
    () =>
      shownBooks.map((book) => {
        const collapsed = !searching && !expandedBooks.has(book.id);
        return { book, collapsed, data: collapsed ? [] : book.contacts };
      }),
    [shownBooks, searching, expandedBooks],
  );

  const renderContact = (c: Contact, readOnly: boolean) => (
    <View
      accessible
      accessibilityRole="button"
      accessibilityLabel={
        [c.display_name, subtitle(c)].filter(Boolean).join(', ') + pendingSuffix(t, c)
      }
      accessibilityHint={t('mobile.contactHint')}
      accessibilityActions={
        readOnly
          ? [{ name: 'activate', label: t('dialogs.contact.editTitle') }]
          : [
              { name: 'activate', label: t('dialogs.contact.editTitle') },
              { name: 'delete', label: t('dialogs.contact.delete') },
            ]
      }
      onAccessibilityAction={(e) => {
        if (e.nativeEvent.actionName === 'delete' && !readOnly) removeContact(c);
        else editContact(c);
      }}
      style={styles.row}
    >
      <Pressable accessible={false} onPress={() => editContact(c)} style={styles.rowText}>
        <Text style={styles.contactName}>
          <PendingGlyph item={c} />
          {c.display_name}
        </Text>
        {subtitle(c) !== '' && <Text style={styles.contactSub}>{subtitle(c)}</Text>}
      </Pressable>
      {/* Read-only book (a directory / GAL): view-only — no delete. */}
      {!readOnly && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${t('dialogs.contact.delete')}: ${c.display_name}`}
          onPress={() => removeContact(c)}
          style={({ pressed }) => [styles.deleteButton, pressed && styles.pressed]}
        >
          <Text style={styles.deleteButtonText}>{t('dialogs.contact.delete')}</Text>
        </Pressable>
      )}
    </View>
  );

  return (
    // VoiceOver MAGIC TAP (two-finger double-tap) = the screen's primary
    // create action: a new contact (same flow as the add button).
    <MagicTapView style={styles.screen} onMagicTap={addContact}>
      <View style={styles.actionBar}>
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: writableListId == null }}
          accessibilityLabel={t('dialogs.contact.createTitle')}
          disabled={writableListId == null}
          onPress={addContact}
          style={({ pressed }) => [
            styles.primaryButton,
            pressed && styles.primaryPressed,
            writableListId == null && styles.primaryDisabled,
          ]}
        >
          <Text style={styles.primaryButtonText}>{t('dialogs.contact.createTitle')}</Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('mobile.manageContactLists')}
          onPress={() => navigation.navigate('ContactLists')}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
        >
          <Text style={styles.ghostButtonText}>{t('mobile.manageContactLists')}</Text>
        </Pressable>
        {/* Contact sync runs automatically (periodic + the header sync action);
            the manual control + full settings live under Settings → Contacts. */}
      </View>

      {/* Last-synced line only once a sync has actually recorded a time AND a
          syncable account exists — never the misleading "never synced" while
          contacts are already showing. */}
      {hasSyncable && syncStatus?.last_synced_at != null && (
        <Text style={styles.lastSynced} accessibilityRole="text">
          {lastSynced}
        </Text>
      )}

      {/* Search is a SUPERSET of browse (local FTS + every provider, incl.
          directories), so the bar shows whenever any book exists — a hidden one
          too, as the field must not go while you empty it — and even if browse
          loaded zero contacts (a throttled directory, a transient error). */}
      {!loading && (allBooks.length > 0 || searching) && (
        <View style={styles.searchBar}>
          <TextInput
            style={styles.searchInput}
            value={query}
            onChangeText={setQuery}
            placeholder={t('views.contacts.searchPlaceholder')}
            accessibilityLabel={t('views.contacts.searchLabel')}
            autoCapitalize="none"
            autoCorrect={false}
            clearButtonMode="while-editing"
          />
          {/* Announce "searching"/"N results" — but NOT "0 results" (the empty
              placeholder below is the single polite announcer for no hits). */}
          {searching && (searchPending || total > 0) && (
            <SaidText style={styles.searchCount} sayFirst quiet={searchPending}>
              {searchPending
                ? t('views.contacts.searching')
                : t('views.contacts.searchResults', { count: total })}
            </SaidText>
          )}
        </View>
      )}

      {writeError != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {writeError}
        </Text>
      )}
      {searchError != null && (
        <Text style={styles.error} accessibilityRole="text">
          {searchError}
        </Text>
      )}
      {error != null && error !== writeError && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {loading ? (
        <Text style={styles.muted} accessibilityLabel={t('mobile.loading')}>
          {t('mobile.loading')}
        </Text>
      ) : !searching && total === 0 && error == null ? (
        <Text style={styles.muted}>{t('mobile.noContacts')}</Text>
      ) : searchError != null ? null : searching && !searchPending && total === 0 ? (
        <SaidText style={styles.muted} sayFirst>
          {t('views.contacts.searchEmpty', { query: query.trim() })}
        </SaidText>
      ) : (
        <SectionList
          accessibilityRole="list"
          sections={sections}
          keyExtractor={lastingKey}
          contentContainerStyle={styles.list}
          keyboardShouldPersistTaps="handled"
          refreshControl={
            <RefreshControl refreshing={refreshing} onRefresh={onRefresh} />
          }
          stickySectionHeadersEnabled={false}
          initialNumToRender={20}
          windowSize={11}
          // NOT removeClippedSubviews: it detaches off-screen rows and breaks
          // BACKWARD VoiceOver/TalkBack navigation (a previous-element swipe
          // escapes the list into the chrome above); windowSize keeps the a11y
          // tree bounded. See TasksScreen for the full rationale.
          removeClippedSubviews={false}
          renderSectionHeader={({ section }) => {
            const label = say(section.book.heading, t);
            // Search shows its results — a plain header. Browsing, the header is
            // a heading (rotor-reachable) that toggles its book open/closed,
            // collapsed by default, announcing its expanded state.
            if (searching) {
              return (
                <Text style={styles.groupHeading} accessibilityRole="header">
                  {label}
                </Text>
              );
            }
            return (
              <Pressable
                accessible
                accessibilityRole="header"
                accessibilityLabel={label}
                accessibilityHint={t('mobile.groupHeaderHint')}
                {...expandedA11y(
                  !section.collapsed,
                  t(section.collapsed ? 'mobile.collapsedState' : 'mobile.expandedState'),
                )}
                onPress={() => toggleBook(section.book.id)}
                style={({ pressed }) => [styles.groupHeadingRow, pressed && styles.pressed]}
              >
                <Text style={styles.twisty} importantForAccessibility="no">
                  {section.collapsed ? '▸' : '▾'}
                </Text>
                <Text style={styles.groupHeading} importantForAccessibility="no">
                  {label}
                </Text>
              </Pressable>
            );
          }}
          renderSectionFooter={({ section }) =>
            !section.collapsed && section.book.contacts.length === 0 ? (
              <Text style={styles.muted}>{t('mobile.noContacts')}</Text>
            ) : null
          }
          renderItem={({ item, section }) => renderContact(item, section.book.read_only)}
        />
      )}
    </MagicTapView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    actionBar: {
      flexDirection: 'row',
      flexWrap: 'wrap',
      gap: 10,
      padding: 12,
      alignItems: 'center',
    },
    searchBar: { paddingHorizontal: 12, paddingBottom: 8, gap: 6 },
    searchInput: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    searchCount: { fontSize: 13, color: c.textSecondary },
    lastSynced: { fontSize: 13, color: c.textSecondary, paddingHorizontal: 12, paddingBottom: 6 },
    primaryButton: {
      flex: 1,
      paddingVertical: 12,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    primaryPressed: { backgroundColor: c.accentPressed },
    primaryDisabled: { backgroundColor: c.accentDisabled },
    primaryButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    ghostButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    ghostButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
    list: { gap: 18, padding: 16 },
    group: { gap: 10 },
    groupHeading: { fontSize: 16, fontWeight: '700', color: c.textLabel },
    // Browse: the collapsible book header (twisty + name); search reuses the
    // bare groupHeading text above.
    groupHeadingRow: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      paddingVertical: 10,
      paddingHorizontal: 12,
    },
    twisty: { fontSize: 16, width: 18, textAlign: 'center', color: c.textLabel },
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
    rowText: { flex: 1, gap: 2 },
    contactName: { fontSize: 18, fontWeight: '600', color: c.textPrimary },
    contactSub: { fontSize: 14, color: c.textSecondary },
    deleteButton: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
    },
    deleteButtonText: { fontSize: 15, fontWeight: '600', color: c.danger },
    pressed: { opacity: 0.7 },
    muted: { fontSize: 15, color: c.textSecondary, padding: 16 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger, paddingHorizontal: 16 },
  });
