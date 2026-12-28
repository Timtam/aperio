import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { containerDeleteKeys, readErrorMessage, writeErrorMessage } from '@aperio/shared';
import {
  AccessibilityInfo,
  Alert,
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

import { listColorLabels } from '../api/colorLabels';
import { renameContainer, setContainerColorLabel } from '../api/containerColor';
import {
  ContactList,
  createContactList,
  deleteContactList,
  listContactLists,
} from '../api/contacts';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import type { RootStackScreenProps } from '../navigation/types';
import { useCacheReload } from '../state/cacheObserver';
import { useContactVisibility } from '../state/contactVisibility';
import { useTheme, useThemedStyles, type ThemeColors } from '../theme';

// Address-book management — create, rename, recolour, and delete address books.
// The mobile parallel of the Tasks ListsScreen, reached from ContactsScreen
// (which shows all books' contacts but offers no book-level management).
// Screen-reader-first: a name field + Add, then a list of books. "Edit" opens an
// in-place panel — a name field (writable books only; rename writes to the
// source) + a colour picker (ALL books, even read-only/provider ones: a contact
// list's colour is a host-local override, not a provider write). Delete is
// for local, writable books only (`deletable`). Create makes a LOCAL book (the bridge takes the name only).
//
// A row is ONE accessible element: a switch carrying the book's identity, with
// Edit and Delete as rotor actions. The buttons stay on screen for sighted
// users and are hidden from the reader — one element for the reader, an
// unchanged surface for everyone else.

/** Whether the phone offers deleting this book: a local, writable one. The
 *  host deletes local books only, as the desktop offers it (review round 3). */
function deletable(book: ContactList): boolean {
  return !book.read_only && book.account_id === 'local';
}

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
  // Address-book visibility (hide a book from the Contacts browse + search).
  const { hidden: hiddenBooks, toggle: toggleVisibility } = useContactVisibility();

  const [lists, setLists] = useState<ContactList[]>([]);
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  const [newName, setNewName] = useState('');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // The book being edited in place (id) + its draft name + draft colour-label id
  // ('' = no colour).
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState('');
  const [editColor, setEditColor] = useState('');
  // While an edit is on its way: a second save could reach the provider first.
  const [saving, setSaving] = useState(false);

  const rowTags = useRef<Record<string, number | null>>({});
  const pendingFocusId = useRef<string | null>(null);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [books, labels] = await Promise.all([
        listContactLists(),
        listColorLabels().catch(() => [] as ColorLabel[]),
      ]);
      setLists(books);
      setColorLabels(labels);
    } catch (err) {
      const message = readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    } finally {
      setLoading(false);
    }
  }, [announce, t]);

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

  /** The book's resolved colour hex (bound label's live hex, else native), or
   *  undefined — a swatch for sighted users. */
  const colorHex = useCallback(
    (book: ContactList): string | undefined => {
      if (book.color_label) {
        const label = colorLabels.find((l) => l.id === book.color_label);
        if (label) return label.hex;
      }
      return book.color?.hex ?? undefined;
    },
    [colorLabels],
  );

  const addBook = useCallback(async () => {
    const name = newName.trim();
    if (name.length === 0) {
      setError(t('sidebar.contactListNameRequired'));
      announce(t('sidebar.contactListNameRequired'));
      return;
    }
    setError(null);
    try {
      const created = await createContactList(name);
      setNewName('');
      pendingFocusId.current = created.id;
      announce(t('sidebar.contactListCreated', { name }));
      await load();
    } catch (err) {
      const message = writeErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    }
  }, [announce, load, newName, t]);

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
      if (saving) return;
      const wantName = editName.trim();
      // Rename only applies to writable books (it writes to the source); a colour
      // change applies to any book (a host-local override).
      const renaming = !book.read_only && wantName !== book.name;
      if (renaming && wantName.length === 0) {
        setError(t('sidebar.contactListNameRequired'));
        announce(t('sidebar.contactListNameRequired'));
        return;
      }
      const nextColor = editColor === '' ? null : editColor;
      const recolouring = nextColor !== (book.color_label ?? null);
      if (!renaming && !recolouring) {
        cancelEdit();
        return;
      }
      setError(null);
      setSaving(true);
      try {
        if (renaming) await renameContainer(book.id, 'contact_list', wantName);
        if (recolouring) await setContainerColorLabel(book.id, 'contact_list', nextColor);
        setEditingId(null);
        pendingFocusId.current = book.id;
        // The colour picker already spoke its selection; only the rename needs an
        // explicit confirmation announce.
        if (renaming) announce(t('sidebar.contactListRenamed', { name: wantName }));
        await load();
      } catch (err) {
        const message = writeErrorMessage(err, t);
        setError(message);
        announce(t('mobile.error', { message }));
      } finally {
        setSaving(false);
      }
    },
    [announce, cancelEdit, editColor, editName, load, saving, t],
  );

  const removeBook = useCallback(
    (book: ContactList) => {
      // The desktop's question (containerDeleteKeys). Only a local book is
      // offered for deleting, as on the desktop: the phone's host deletes
      // local books only, and an account's book would fail after a question
      // that promised it gone at the source (review round 3).
      const keys = containerDeleteKeys('contacts');
      Alert.alert(
        t(keys.title),
        t(keys.local, { name: book.name }),
        [
          { text: t('mobile.cancel'), style: 'cancel' },
          {
            text: t('mobile.delete'),
            style: 'destructive',
            onPress: () => {
              void (async () => {
                try {
                  await deleteContactList(book.id);
                  announce(t('sidebar.contactListDeleted', { name: book.name }));
                  await load();
                } catch (err) {
                  const message = writeErrorMessage(err, t);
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

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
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
            const colourName = book.color_label
              ? colorLabels.find((l) => l.id === book.color_label)?.name
              : undefined;
            const rowLabel = colourName
              ? `${book.name}${t('mobile.colorLabelSuffix', { name: colourName })}`
              : book.name;
            return editingId === book.id ? (
              <View key={book.id} style={styles.editPanel}>
                {!book.read_only && (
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
                    accessibilityState={{ disabled: saving }}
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
                  accessibilityState={{ checked: !hiddenBooks.has(book.id) }}
                  accessibilityLabel={rowLabel}
                  accessibilityHint={t('mobile.visibilityRowHint')}
                  accessibilityActions={
                    !deletable(book)
                      ? [{ name: 'edit', label: t('mobile.edit') }]
                      : [
                          { name: 'edit', label: t('mobile.edit') },
                          { name: 'delete', label: t('mobile.delete') },
                        ]
                  }
                  onAccessibilityAction={(e) => {
                    const action = e.nativeEvent.actionName;
                    if (action === 'edit') startEdit(book);
                    // Only local, writable books offer a delete action, so the
                    // guard is belt and braces against a stale action list.
                    else if (action === 'delete' && deletable(book)) removeBook(book);
                  }}
                  onPress={() => toggleVisibility(book.id)}
                  style={({ pressed }) => [styles.rowToggle, pressed && styles.pressed]}
                >
                  {colorHex(book) != null && (
                    <View
                      accessible={false}
                      importantForAccessibility="no"
                      style={[styles.colorDot, { backgroundColor: colorHex(book) }]}
                    />
                  )}
                  <Text style={styles.bookName} importantForAccessibility="no">
                    {book.name}
                  </Text>
                  {/* Visual only — the Pressable owns the toggle + the switch
                      a11y trait (announced on toggle, unlike the old checkbox). */}
                  <View pointerEvents="none">
                    <Switch
                      value={!hiddenBooks.has(book.id)}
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
                {deletable(book) && (
                  <Pressable
                    accessibilityElementsHidden
                    importantForAccessibility="no-hide-descendants"
                    onPress={() => removeBook(book)}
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
