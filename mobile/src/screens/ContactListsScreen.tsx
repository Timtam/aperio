import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  containerColor,
  containerOffers,
  inSourceOrder,
  labelsLookup,
  readErrorMessage,
} from '@aperio/shared';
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

import type { ColorLabel } from '@aperio/shared';

import { listAccounts } from '../api/accounts';
import { listColorLabels } from '../api/colorLabels';
import { ContactList, listContactLists } from '../api/contacts';
import { sayAfterFocusMoveEverywhere, showSaid } from '../a11y/said';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import type { RootStackScreenProps } from '../navigation/types';
import { useCacheReload } from '../state/cacheObserver';
import { useActing } from '../state/useContainerActions';
import { useShow, useShown } from '../state/visibility';
import { useTheme, useThemedStyles, type ThemeColors } from '../theme';

// Address-book management — create, rename, recolour, and delete address books.
// The mobile parallel of the Tasks ListsScreen, reached from ContactsScreen
// (which shows all books' contacts but offers no book-level management).
// Screen-reader-first: a name field + Add, then a list of books. "Edit" opens an
// in-place panel with what the core says this book offers (`containerOffers`): its name,
// its colour. A new book is kept on this device.
//
// A row is ONE accessible element: a switch carrying the book's identity, with
// Edit and Delete as rotor actions. The buttons stay on screen for sighted
// users and are hidden from the reader — one element for the reader, an
// unchanged surface for everyone else.

export default function ContactListsScreen({
  navigation,
}: RootStackScreenProps<'ContactLists'>) {
  const { t } = useTranslation();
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
  const styles = useThemedStyles(makeStyles);
  const { colors } = useTheme();

  const [lists, setLists] = useState<ContactList[]>([]);
  // A hidden book is left out of the contacts and of a search in them.
  const { ids: shown } = useShown('contacts', lists);
  const show = useShow();
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  const [newName, setNewName] = useState('');
  const [loading, setLoading] = useState(true);
  const { actions, busy, error, act, ask } = useActing();
  const [unread, setUnread] = useState<string | null>(null);
  // The book being edited in place (id) + its draft name + draft colour-label id
  // ('' = no colour).
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState('');
  const [editColor, setEditColor] = useState('');

  const rowTags = useRef<Record<string, number | null>>({});
  const pendingFocusId = useRef<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setUnread(null);
    try {
      const [books, labels, accounts] = await Promise.all([
        listContactLists(),
        listColorLabels().catch(() => [] as ColorLabel[]),
        listAccounts(),
      ]);
      setLists(inSourceOrder(accounts, books));
      setColorLabels(labels);
    } catch (err) {
      const message = readErrorMessage(err, t);
      showSaid(setUnread, message, t('mobile.error', { message }));
    } finally {
      setLoading(false);
    }
  }, [t]);

  // Reload on mount + whenever the screen regains focus.
  useEffect(() => {
    const unsubscribe = navigation.addListener('focus', () => void load());
    void load();
    return unsubscribe;
  }, [navigation, load]);

  // Live-update the book list while focused when an external contact-cache
  // refresh lands (the root observer already announced it politely).
  useCacheReload('contacts', load);

  // After a create/edit, move screen-reader focus to the affected row once the
  // refreshed list re-renders.
  useEffect(() => {
    if (pendingFocusId.current == null) return;
    const id = pendingFocusId.current;
    pendingFocusId.current = null;
    const tag = rowTags.current[id];
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, [lists]);

  const labelsById = useMemo(() => labelsLookup(colorLabels), [colorLabels]);

  const addBook = useCallback(async () => {
    const told = await act(() => actions.create({ kind: 'contacts', name: newName }));
    if (told === null) return;
    setNewName('');
    pendingFocusId.current = told.answer?.id ?? null;
    await load();
    sayAfterFocusMoveEverywhere(told.said);
  }, [act, actions, load, newName]);

  const startEdit = useCallback((book: ContactList) => {
    setEditingId(book.id);
    setEditName(book.name);
    setEditColor(book.color_label ?? '');
  }, []);

  const cancelEdit = useCallback(() => {
    setEditingId(null);
    setEditName('');
    setEditColor('');
  }, []);

  const saveEdit = useCallback(
    async (book: ContactList) => {
      const at = { kind: 'contacts' as const, id: book.id, name: book.name };
      const said: string[] = [];
      if (editName !== book.name) {
        const told = await act(() => actions.rename(at, editName));
        if (told === null) return;
        said.push(told.said);
      }
      const colour = editColor || null;
      if (colour !== book.color_label) {
        const told = await act(() => actions.colour(at, colour));
        if (told === null) return;
        said.push(told.said);
      }
      setEditingId(null);
      pendingFocusId.current = book.id;
      await load();
      sayAfterFocusMoveEverywhere(said.join(' '));
    },
    [act, actions, editColor, editName, load],
  );

  const removeBook = useCallback(
    async (book: ContactList) => {
      const at = { kind: 'contacts' as const, id: book.id, name: book.name };
      const told = await ask((asker) => actions.remove(at, asker));
      if (told === null) return;
      await load();
      AccessibilityInfo.announceForAccessibility(told.said);
    },
    [actions, ask, load],
  );

  return (
    <View style={styles.screen}>
      <View style={styles.form}>
        <TextInput
          style={styles.input}
          value={newName}
          onChangeText={setNewName}
          placeholder={t('sidebar.newContactList')}
          accessibilityLabel={t('sidebar.newContactList')}
          returnKeyType="done"
          onSubmitEditing={() => void addBook()}
        />
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('sidebar.newContactList')}
          onPress={() => void addBook()}
          style={({ pressed }) => [styles.button, pressed && styles.buttonPressed]}
        >
          <Text style={styles.buttonText}>{t('sidebar.newContactList')}</Text>
        </Pressable>
      </View>

      {(error ?? unread) != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error ?? unread}
        </Text>
      )}

      {loading ? (
        <Text style={styles.muted} accessibilityLabel={t('mobile.loading')}>
          {t('mobile.loading')}
        </Text>
      ) : lists.length === 0 ? (
        <Text style={styles.muted}>{t('mobile.noContacts')}</Text>
      ) : (
        <ScrollView
          accessibilityRole="list"
          contentContainerStyle={styles.list}
          keyboardShouldPersistTaps="handled"
        >
          {lists.map((book) => {
            // The swatch is nothing to a reader, so the colour's NAME rides the
            // row label — same as the calendar catalogue.
            const { hex, labelName: colourName } = containerColor(book, labelsById);
            const rowLabel = colourName
              ? `${book.name}${t('mobile.colorLabelSuffix', { name: colourName })}`
              : book.name;
            const offers = containerOffers('contacts', book);
            return editingId === book.id ? (
              <View key={book.id} style={styles.editPanel}>
                {offers.includes('rename') && (
                  <TextInput
                    style={styles.editInput}
                    value={editName}
                    onChangeText={setEditName}
                    accessibilityLabel={t('mobile.rename')}
                    autoFocus
                    returnKeyType="done"
                    onSubmitEditing={() => void saveEdit(book)}
                  />
                )}
                <ColorLabelSelect
                  value={editColor}
                  labels={colorLabels}
                  onChange={setEditColor}
                />
                <View style={styles.editActions}>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.save')}
                    accessibilityState={{ disabled: busy }}
                    onPress={() => void saveEdit(book)}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.save')}</Text>
                  </Pressable>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('mobile.cancel')}
                    onPress={cancelEdit}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.cancel')}</Text>
                  </Pressable>
                </View>
              </View>
            ) : (
              <View key={book.id} style={styles.row}>
                <Pressable
                  ref={(node) => {
                    rowTags.current[book.id] = node ? (findNodeHandle(node) ?? null) : null;
                  }}
                  accessible
                  accessibilityRole="switch"
                  accessibilityState={{ checked: shown.has(book.id) }}
                  accessibilityLabel={rowLabel}
                  accessibilityHint={t('mobile.visibilityRowHint')}
                  accessibilityActions={
                    offers.includes('delete')
                      ? [
                          { name: 'edit', label: t('mobile.edit') },
                          { name: 'delete', label: t('mobile.delete') },
                        ]
                      : [{ name: 'edit', label: t('mobile.edit') }]
                  }
                  onAccessibilityAction={(e) => {
                    const action = e.nativeEvent.actionName;
                    if (action === 'edit') startEdit(book);
                    else if (action === 'delete') void removeBook(book);
                  }}
                  onPress={() => show('contacts', [book.id], !shown.has(book.id))}
                  style={({ pressed }) => [styles.rowToggle, pressed && styles.pressed]}
                >
                  {hex != null && (
                    <View
                      accessible={false}
                      importantForAccessibility="no"
                      style={[styles.colorDot, { backgroundColor: hex }]}
                    />
                  )}
                  <Text style={styles.bookName} importantForAccessibility="no">
                    {book.name}
                  </Text>
                  {/* Visual only — the Pressable owns the toggle + the switch
                      a11y trait (announced on toggle, unlike the old checkbox). */}
                  <View pointerEvents="none">
                    <Switch
                      value={shown.has(book.id)}
                      trackColor={{ false: colors.border, true: colors.accent }}
                      importantForAccessibility="no"
                      accessibilityElementsHidden
                    />
                  </View>
                </Pressable>
                {/* Sighted-only twins of the row's rotor actions. */}
                <Pressable
                  accessibilityElementsHidden
                  importantForAccessibility="no-hide-descendants"
                  onPress={() => startEdit(book)}
                  style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                >
                  <Text style={styles.smallButtonText}>{t('mobile.edit')}</Text>
                </Pressable>
                {offers.includes('delete') && (
                  <Pressable
                    accessibilityElementsHidden
                    importantForAccessibility="no-hide-descendants"
                    onPress={() => void removeBook(book)}
                    style={({ pressed }) => [styles.deleteButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.deleteButtonText}>{t('mobile.delete')}</Text>
                  </Pressable>
                )}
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
      gap: 12,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    // The whole left side of the row: swatch, name and the switch.
    rowToggle: {
      flex: 1,
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingVertical: 8,
      paddingHorizontal: 2,
    },
    bookName: { flex: 1, fontSize: 18, fontWeight: '600', color: c.textPrimary },
    colorDot: {
      width: 14,
      height: 14,
      borderRadius: 7,
      borderWidth: 1,
      borderColor: c.borderOverlay,
    },
    editPanel: {
      gap: 10,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.accent,
      backgroundColor: c.surface,
    },
    editInput: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    editActions: { flexDirection: 'row', gap: 10 },
    smallButton: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    smallButtonText: { fontSize: 15, fontWeight: '600', color: c.accent },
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
