import * as ImagePicker from 'expo-image-picker';
import { useCallback, useEffect, useMemo, useRef, useState, type Ref } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Image,
  Pressable,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  View,
  type ViewInstance,
} from 'react-native';

import {
  type Contact,
  type ContactList,
  type ContactPhoto,
  getContactPhoto,
  getContacts,
  listContactLists,
} from '../api/contacts';
import {
  ADDRESS_LABELS,
  type ContactForm,
  contactFormChanged,
  contactFormOf,
  contactFormWith,
  contactPhotoRefused,
  type ContactToSave,
  goesBy,
  type NamePart,
  newContactForm,
  pendingEditorNote,
  readErrorMessage,
  type TypedAddress,
  type TypedChannel,
} from '@aperio/shared';

import { CloseOnlyNotice } from '../components/CloseOnlyNotice';
import { ContactLabelButton } from '../components/ContactLabelButton';
import { ContactToRead } from '../components/ContactToRead';
import { DateTimeFieldButton } from '../components/DateTimeFieldButton';
import { FormScrollView } from '../components/FormScrollView';
import { useActionHeader } from '../components/useActionHeader';
import { useCancelHeader } from '../components/useCancelHeader';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { formatLocalDate } from '../intl/dateTimeField';
import { sayAfterFocusMoveEverywhere, showSaid } from '../a11y/said';
import { useListFocusManager } from '../a11y/useListFocusManager';
import type { RootStackScreenProps } from '../navigation/types';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { useContactActions } from '../state/useContactActions';
import { useUnsaved } from '../state/useUnsaved';
import { useTheme, useThemedStyles, type ThemeColors } from '../theme';

// Create / edit a contact OR a distribution list (group). Screen-reader-first:
// every field is a labelled stop; the address book is a radio group (no native
// select); emails, phone numbers and websites are LABELLED rows — one value
// per row with its label on a button that opens the choice in a dialog, so a
// screen reader announces "mobile" before the digits and a contact with four
// numbers still takes four swipes, not two dozen. Postal addresses are the
// same dynamic-row shape (empty rows drop on save), plus birthday and
// anniversary, job title and department. A "distribution list" switch turns
// the person fields into a members editor (one "Name <email>" / bare email per
// line), exactly like the desktop. The avatar is shown (a real image for sighted
// users + an accessible alt), can be set from the device photo library (the
// image picker), and removed; saving writes it. The core has the form's rules, asks,
// saves and says what became of it (DESIGN-core-frontends.md §3.36).

export default function ContactEditorModal({
  route,
  navigation,
}: RootStackScreenProps<'ContactEditor'>) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { colors } = useTheme();
  const { contactId, listId } = route.params;
  const editing = contactId != null;
  const { begin, save: saveForm } = useContactActions();

  const [lists, setLists] = useState<ContactList[]>([]);
  const [form, setForm] = useState(() => newContactForm(listId));
  const [untouched, setUntouched] = useState(form);
  const update = useCallback(
    <K extends keyof ContactForm>(key: K, value: ContactForm[K]) =>
      setForm((prev) => ({ ...prev, [key]: value })),
    [],
  );
  /** The name shown follows, until you write that yourself. */
  const setNamePart = (part: NamePart, to: string) =>
    setForm((prev) => contactFormWith(prev, { set: 'name', part, to }));
  const addressFocus = useListFocusManager(form.addresses.length);
  /** The contact that is edited, once it is loaded. */
  const [original, setOriginal] = useState<Contact | null>(null);
  /** Its photo as it is stored, once it was read. */
  const [storedPhoto, setStoredPhoto] = useState<ContactPhoto | null>(null);
  /** What saving makes of it; `null` where it stays. */
  const [photoChange, setPhotoChange] = useState<ContactToSave['photo']>(null);
  const photo = photoChange ? photoChange.to : storedPhoto;
  const photoButtonRef = useRef<ViewInstance | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // What the editor says in place of the form once a save landed in part:
  // saving again would create the contact or group twice (273).
  const { notice, showNotice } = useCloseOnlyNotice();
  const isChanged = useMemo(
    () => photoChange !== null || contactFormChanged(form, untouched),
    [form, untouched, photoChange],
  );
  // The notice has its own way out.
  const leave = useUnsaved(isChanged && notice === null);
  const closeNotice = useCallback(() => navigation.goBack(), [navigation]);
  // Left while it runs, a save would go on unseen, and what it asks or left behind would
  // never be said.
  useCancelHeader(navigation, 'mobile.cancel', {
    close: notice != null ? closeNotice : undefined,
    writing: busy,
  });

  // In another language it is not read again: that would take away what was typed.
  const words = useRef(t);
  words.current = t;
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const all = await listContactLists();
        if (cancelled) return;
        // Writable books are the create/move targets; always include the
        // contact's current book even if read-only so editing still works.
        setLists(all.filter((l) => !l.read_only || l.id === listId));
        if (contactId == null) return;
        const found = (await getContacts(listId)).find((c) => goesBy(c, contactId));
        if (cancelled) return;
        // A miss (e.g. a directory hit the re-enumeration didn't return) must
        // NOT leave a silent blank form that would save as a junk create.
        if (!found) {
          showSaid(setError, words.current('dialogs.contact.loadFailed'));
          return;
        }
        setOriginal(found);
        setForm(contactFormOf(found));
        setUntouched(contactFormOf(found));
        if (!found.has_photo) return;
        try {
          const stored = await getContactPhoto(found.id, found.list_id);
          if (!cancelled) setStoredPhoto(stored);
        } catch {
          // The editor works without it.
          if (!cancelled) showSaid(setError, words.current('dialogs.contact.photoLoadFailed'));
        }
      } catch (err) {
        if (!cancelled) showSaid(setError, readErrorMessage(err, words.current));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [contactId, listId]);

  const listOptions = useMemo(
    () => lists.map((l) => ({ value: l.id, label: l.name })),
    [lists],
  );

  // A read-only address book (e.g. a directory / GAL): the contact is only read.
  const book = lists.find((l) => l.id === (original ?? form).list_id);
  const viewOnly = editing && (book?.read_only ?? false);
  /** There is nothing to edit before it has come. A blank form would save as another one. */
  const isAwaited = editing && original == null;

  const save = useCallback(async () => {
    const asker = begin();
    if (asker === null) return;
    setBusy(true);
    setError(null);
    const told = await saveForm({ form, contact: original, photo: photoChange }, asker);
    setBusy(false);
    if (told === null) return;
    if (told.stands === 'nothing') {
      showSaid(setError, told.said);
    } else if (told.stands === 'partly') {
      showNotice(told.said);
    } else {
      AccessibilityInfo.announceForAccessibility(told.said);
      leave(() => navigation.goBack());
    }
  }, [begin, form, leave, navigation, original, photoChange, saveForm, showNotice]);

  const removePhoto = () => {
    // One that was only chosen is not at the provider yet.
    setPhotoChange(original?.has_photo ? { to: null } : null);
    setError(null);
    // The button goes with the photo.
    const tag = findNodeHandle(photoButtonRef.current);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    sayAfterFocusMoveEverywhere(t('dialogs.contact.photoCleared'));
  };

  // Pick an image from the device library; a cancel / denied permission is
  // silent.
  const pickPhoto = async () => {
    // A second photo refused for the same reason is told of again.
    setError(null);
    const perm = await ImagePicker.requestMediaLibraryPermissionsAsync();
    if (!perm.granted) return;
    const result = await ImagePicker.launchImageLibraryAsync({
      mediaTypes: 'images',
      base64: true,
      quality: 0.7,
    });
    if (result.canceled) return;
    const { base64, mimeType } = result.assets[0];
    if (base64 == null) {
      showSaid(setError, t('dialogs.contact.photoLoadFailed'));
      return;
    }
    const picked = { content_type: mimeType ?? 'image/jpeg', data: base64 };
    // base64 decodes to ~3/4 of its length in bytes.
    const bytes = Math.floor((base64.length * 3) / 4);
    const refused = contactPhotoRefused(picked.content_type, bytes, t);
    if (refused) {
      showSaid(setError, refused);
      return;
    }
    setPhotoChange({ to: picked });
    AccessibilityInfo.announceForAccessibility(t('dialogs.contact.photoChosen'));
  };

  const addAddress = () => {
    addressFocus.onAdd();
    setForm((prev) => contactFormWith(prev, { set: 'another', of: 'addresses' }));
  };

  const removeAddress = (index: number) => {
    addressFocus.onRemove(index);
    update('addresses', form.addresses.filter((_, i) => i !== index));
    sayAfterFocusMoveEverywhere(t('dialogs.contact.addressRemoved', { index: index + 1 }));
  };

  const updateAddress = (index: number, field: keyof TypedAddress, value: string) =>
    update(
      'addresses',
      form.addresses.map((row, i) => (i === index ? { ...row, [field]: value } : row)),
    );

  // Save in the header, always on screen: below the fold, with the keyboard
  // open, VoiceOver did not scroll down to it (useActionHeader). Not for a
  // contact shown read-only, nor before there is one.
  const saveFromHeader = useCallback(() => void save(), [save]);
  useActionHeader(
    navigation,
    notice == null && !viewOnly && !isAwaited
      ? { label: t('mobile.save'), onPress: saveFromHeader, disabled: busy }
      : null,
  );

  if (notice != null) {
    return (
      <CloseOnlyNotice
        title={t(editing ? 'dialogs.contact.editTitle' : 'dialogs.contact.createTitle')}
        sentence={notice}
        onClose={closeNotice}
      />
    );
  }

  const errorLine = error != null && (
    <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
      {error}
    </Text>
  );
  if (isAwaited) {
    return (
      <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
        {errorLine || <Text style={styles.hint}>{t('mobile.loading')}</Text>}
      </FormScrollView>
    );
  }

  const picture = photo != null && (
    <Image
      source={{ uri: `data:${photo.content_type};base64,${photo.data}` }}
      style={styles.photo}
      accessible
      accessibilityRole="image"
      accessibilityLabel={t('dialogs.contact.photoAltSet', { name: form.display_name })}
    />
  );

  const photoLabel = t(photo ? 'dialogs.contact.photoReplace' : 'dialogs.contact.photoChoose');

  if (viewOnly) {
    return (
      <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
        {errorLine}
        <Text style={styles.readOnlyBanner} accessibilityRole="text">
          {t('dialogs.contact.readOnlyHint')}
        </Text>
        {picture}
        <ContactToRead form={form} book={book?.name ?? ''} />
      </FormScrollView>
    );
  }

  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      {errorLine}
      {original?.pending != null && (
        <Text style={styles.hint}>{pendingEditorNote(t, original, 'contact')}</Text>
      )}

      <Field
        label={t('dialogs.contact.displayNameLabel')}
        hint={form.is_group ? undefined : t('dialogs.contact.displayNameAutoHint')}
      >
        <TextInput
          style={styles.input}
          value={form.display_name}
          onChangeText={(v) => update('display_name', v)}
          accessibilityLabel={t('dialogs.contact.displayNameLabel')}
        />
      </Field>

      {/* Photo — a person's avatar (a distribution list has none). A real image
          for sighted users carrying an accessible alt; pick from the device
          library (new + existing) and remove. */}
      {!form.is_group && (
        <View style={styles.field}>
          <Text style={styles.label} accessibilityRole="header">
            {t('dialogs.contact.photoSectionLabel')}
          </Text>
          {picture || (
            <Text
              style={styles.hint}
              accessibilityLabel={t('dialogs.contact.photoAltNone', { name: form.display_name })}
            >
              {t('dialogs.contact.photoNone')}
            </Text>
          )}
          <View style={styles.photoActions}>
            <Pressable
              ref={photoButtonRef}
              accessibilityRole="button"
              accessibilityState={{ disabled: busy }}
              accessibilityLabel={photoLabel}
              disabled={busy}
              onPress={() => void pickPhoto()}
              style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
            >
              <Text style={styles.addButtonText}>{photoLabel}</Text>
            </Pressable>
            {photo != null && (
              <Pressable
                accessibilityRole="button"
                accessibilityState={{ disabled: busy }}
                accessibilityLabel={t('dialogs.contact.photoRemove')}
                disabled={busy}
                onPress={removePhoto}
                style={({ pressed }) => [styles.removeButton, pressed && styles.pressed]}
              >
                <Text style={styles.removeButtonText}>{t('dialogs.contact.photoRemove')}</Text>
              </Pressable>
            )}
          </View>
        </View>
      )}

      {/* Distribution-list switch: turns the person fields into a members
          editor (the wire marks a group by members != null). One switch node
          for SR (the Pressable owns role/checked/label/tap; the inner Switch is
          the visual indicator, hidden + non-interactive). */}
      <Pressable
        accessibilityRole="switch"
        accessibilityState={{ checked: form.is_group }}
        accessibilityLabel={t('dialogs.contact.isGroupLabel')}
        onPress={() => update('is_group', !form.is_group)}
        style={({ pressed }) => [styles.switchRow, pressed && styles.pressed]}
      >
        <Text style={styles.switchLabel} importantForAccessibility="no">
          {t('dialogs.contact.isGroupLabel')}
        </Text>
        <View pointerEvents="none">
          <Switch
            value={form.is_group}
            trackColor={{ false: colors.border, true: colors.accent }}
            importantForAccessibility="no"
            accessibilityElementsHidden
          />
        </View>
      </Pressable>

      {form.is_group && (
        <Field
          label={t('dialogs.contact.membersLabel')}
          hint={t('dialogs.contact.membersHint')}
        >
          <TextInput
            style={[styles.input, styles.multiline]}
            value={form.members}
            onChangeText={(v) => update('members', v)}
            placeholder={t('dialogs.contact.membersPlaceholder')}
            accessibilityLabel={t('dialogs.contact.membersLabel')}
            autoCapitalize="none"
            autoCorrect={false}
            multiline
          />
        </Field>
      )}

      {!form.is_group && (
        <>
          <Field label={t('dialogs.contact.givenNameLabel')}>
            <TextInput
              style={styles.input}
              value={form.given_name}
              onChangeText={(v) => setNamePart('given_name', v)}
              accessibilityLabel={t('dialogs.contact.givenNameLabel')}
            />
          </Field>

          <Field label={t('dialogs.contact.familyNameLabel')}>
            <TextInput
              style={styles.input}
              value={form.family_name}
              onChangeText={(v) => setNamePart('family_name', v)}
              accessibilityLabel={t('dialogs.contact.familyNameLabel')}
            />
          </Field>

          {/* Honorific prefix + suffix — the vCard `N` components Apple calls
              Prefix/Suffix ("Prof. Dr." … "jun."), beside the name they belong to. */}
          <Field label={t('dialogs.contact.namePrefixLabel')}>
            <TextInput
              style={styles.input}
              value={form.name_prefix}
              onChangeText={(v) => setNamePart('name_prefix', v)}
              accessibilityLabel={t('dialogs.contact.namePrefixLabel')}
            />
          </Field>

          <Field label={t('dialogs.contact.nameSuffixLabel')}>
            <TextInput
              style={styles.input}
              value={form.name_suffix}
              onChangeText={(v) => setNamePart('name_suffix', v)}
              accessibilityLabel={t('dialogs.contact.nameSuffixLabel')}
            />
          </Field>
        </>
      )}

      <Field label={t('dialogs.contact.organizationLabel')}>
        <TextInput
          style={styles.input}
          value={form.organization}
          onChangeText={(v) => setNamePart('organization', v)}
          accessibilityLabel={t('dialogs.contact.organizationLabel')}
        />
      </Field>

      {!form.is_group && (
        <>
          <Field label={t('dialogs.contact.jobTitleLabel')}>
            <TextInput
              style={styles.input}
              value={form.job_title}
              onChangeText={(v) => update('job_title', v)}
              accessibilityLabel={t('dialogs.contact.jobTitleLabel')}
            />
          </Field>

          <Field label={t('dialogs.contact.departmentLabel')}>
            <TextInput
              style={styles.input}
              value={form.department}
              onChangeText={(v) => update('department', v)}
              accessibilityLabel={t('dialogs.contact.departmentLabel')}
            />
          </Field>

          {(['emails', 'phone_numbers', 'urls'] as const).map((of) => (
            <ChannelSection
              key={of}
              of={of}
              values={form[of]}
              onChange={(next) => update(of, next)}
              onAdd={() => setForm((prev) => contactFormWith(prev, { set: 'another', of }))}
            />
          ))}

          <DayRow
            words={BIRTHDAY_WORDS}
            value={form.birthday}
            onChange={(day) => update('birthday', day)}
          />
          <DayRow
            words={ANNIVERSARY_WORDS}
            value={form.anniversary}
            onChange={(day) => update('anniversary', day)}
          />

          {/* Postal addresses — a dynamic list of structured rows. */}
          <View style={styles.field}>
            <Text style={styles.label} accessibilityRole="header">
              {t('dialogs.contact.addressesLabel')}
            </Text>
            {form.addresses.length === 0 ? (
              <Text style={styles.hint} accessibilityRole="text">
                {t('dialogs.contact.addressesEmpty')}
              </Text>
            ) : (
              form.addresses.map((addr, i) => (
                <View key={i} style={styles.addressRow}>
                  <Text style={styles.addressHeading} accessibilityRole="header">
                    {`${t('dialogs.contact.addressesLabel')} ${i + 1}`}
                  </Text>
                  <ContactLabelButton
                    buttonRef={addressFocus.registerRow(i)}
                    label={addr.label}
                    offered={ADDRESS_LABELS}
                    fieldLabel={`${t('dialogs.contact.addressesLabel')} ${i + 1}`}
                    onChange={(v) => updateAddress(i, 'label', v)}
                  />
                  <Text style={styles.subLabel} aria-hidden>
                    {t('dialogs.contact.addressStreet')}
                  </Text>
                  <TextInput
                    style={[styles.input, styles.multiline]}
                    value={addr.street}
                    onChangeText={(v) => updateAddress(i, 'street', v)}
                    accessibilityLabel={t('dialogs.contact.addressStreet')}
                    multiline
                  />
                  <Text style={styles.subLabel} aria-hidden>
                    {t('dialogs.contact.addressCity')}
                  </Text>
                  <TextInput
                    style={styles.input}
                    value={addr.city}
                    onChangeText={(v) => updateAddress(i, 'city', v)}
                    accessibilityLabel={t('dialogs.contact.addressCity')}
                  />
                  <Text style={styles.subLabel} aria-hidden>
                    {t('dialogs.contact.addressRegion')}
                  </Text>
                  <TextInput
                    style={styles.input}
                    value={addr.region}
                    onChangeText={(v) => updateAddress(i, 'region', v)}
                    accessibilityLabel={t('dialogs.contact.addressRegion')}
                  />
                  <Text style={styles.subLabel} aria-hidden>
                    {t('dialogs.contact.addressPostalCode')}
                  </Text>
                  <TextInput
                    style={styles.input}
                    value={addr.postal_code}
                    onChangeText={(v) => updateAddress(i, 'postal_code', v)}
                    accessibilityLabel={t('dialogs.contact.addressPostalCode')}
                    autoCapitalize="characters"
                    autoCorrect={false}
                  />
                  <Text style={styles.subLabel} aria-hidden>
                    {t('dialogs.contact.addressCountry')}
                  </Text>
                  <TextInput
                    style={styles.input}
                    value={addr.country}
                    onChangeText={(v) => updateAddress(i, 'country', v)}
                    accessibilityLabel={t('dialogs.contact.addressCountry')}
                  />
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('dialogs.contact.addressRemoveAria', {
                      index: i + 1,
                    })}
                    onPress={() => removeAddress(i)}
                    style={({ pressed }) => [
                      styles.removeButton,
                      pressed && styles.pressed,
                    ]}
                  >
                    <Text style={styles.removeButtonText}>
                      {t('dialogs.contact.addressRemove')}
                    </Text>
                  </Pressable>
                </View>
              ))
            )}
            <Pressable
              ref={addressFocus.registerAdd}
              accessibilityRole="button"
              accessibilityLabel={t('dialogs.contact.addressAdd')}
              onPress={addAddress}
              style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
            >
              <Text style={styles.addButtonText}>
                {t('dialogs.contact.addressAdd')}
              </Text>
            </Pressable>
          </View>
        </>
      )}

      <Field label={t('dialogs.contact.notesLabel')}>
        <TextInput
          style={[styles.input, styles.multiline]}
          value={form.notes}
          onChangeText={(v) => update('notes', v)}
          accessibilityLabel={t('dialogs.contact.notesLabel')}
          multiline
        />
      </Field>

      {listOptions.length > 0 && (
        <SelectFieldButton
          label={t('dialogs.contact.listLabel')}
          value={form.list_id}
          options={listOptions}
          onChange={(id) => update('list_id', id)}
          disabled={busy}
        />
      )}
    </FormScrollView>
  );
}

const BIRTHDAY_WORDS = {
  label: 'dialogs.contact.birthdayLabel',
  hint: 'dialogs.contact.birthdayHint',
  add: 'dialogs.contact.birthdayAdd',
  clear: 'dialogs.contact.birthdayClear',
  cleared: 'dialogs.contact.birthdayCleared',
};
const ANNIVERSARY_WORDS = {
  label: 'dialogs.contact.anniversaryLabel',
  hint: null,
  add: 'dialogs.contact.anniversaryAdd',
  clear: 'dialogs.contact.anniversaryClear',
  cleared: 'dialogs.contact.anniversaryCleared',
};

/** A day that may be missing. */
function DayRow({
  words,
  value,
  onChange,
}: {
  words: typeof BIRTHDAY_WORDS | typeof ANNIVERSARY_WORDS;
  value: string | null;
  onChange: (next: string | null) => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  // Each button makes way for another as it is pressed.
  const focus = useListFocusManager(value === null ? 0 : 1);
  const button = (label: string, onPress: () => void, ref?: Ref<ViewInstance>) => (
    <Pressable
      ref={ref}
      accessibilityRole="button"
      accessibilityLabel={label}
      onPress={onPress}
      style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
    >
      <Text style={styles.ghostButtonText}>{label}</Text>
    </Pressable>
  );
  return (
    <Field label={t(words.label)} hint={words.hint ? t(words.hint) : undefined}>
      {value === null ? (
        button(
          t(words.add),
          () => {
            focus.onAdd();
            onChange(formatLocalDate(new Date()));
          },
          focus.registerAdd,
        )
      ) : (
        <View style={styles.pickerRow}>
          {/* Accessible field button (value in the label, picker in a
              dialog) — the inline compact picker never joined the VoiceOver
              swipe order. */}
          <DateTimeFieldButton
            buttonRef={focus.registerRow(0)}
            label={t(words.label)}
            mode="date"
            value={value}
            onChange={onChange}
          />
          {button(t(words.clear), () => {
            focus.onRemove(0);
            onChange(null);
            sayAfterFocusMoveEverywhere(t(words.cleared));
          })}
        </View>
      )}
    </Field>
  );
}

/** The three labelled channel kinds and the i18n keys / keyboard hints that
 *  differ between them. Everything else about a row is identical, so one
 *  component serves all three instead of three near-copies. */
const CHANNEL_KINDS = {
  emails: {
    legend: 'dialogs.contact.emailsLabel',
    empty: 'dialogs.contact.emailsEmpty',
    add: 'dialogs.contact.emailAdd',
    value: 'dialogs.contact.emailValue',
    remove: 'dialogs.contact.emailRemove',
    removeAria: 'dialogs.contact.emailRemoveAria',
    removed: 'dialogs.contact.emailRemoved',
    keyboard: 'email-address',
  },
  phone_numbers: {
    legend: 'dialogs.contact.phoneNumbersLabel',
    empty: 'dialogs.contact.phonesEmpty',
    add: 'dialogs.contact.phoneAdd',
    value: 'dialogs.contact.phoneValue',
    remove: 'dialogs.contact.phoneRemove',
    removeAria: 'dialogs.contact.phoneRemoveAria',
    removed: 'dialogs.contact.phoneRemoved',
    keyboard: 'phone-pad',
  },
  urls: {
    legend: 'dialogs.contact.urlsLabel',
    empty: 'dialogs.contact.urlsEmpty',
    add: 'dialogs.contact.urlAdd',
    value: 'dialogs.contact.urlValue',
    remove: 'dialogs.contact.urlRemove',
    removeAria: 'dialogs.contact.urlRemoveAria',
    removed: 'dialogs.contact.urlRemoved',
    keyboard: 'url',
  },
} as const;

/** One list of labelled values with an Add button below — the same
 *  repeating-row shape as the postal addresses further down the form, so the
 *  editor has one idiom rather than two.
 *
 *  Each row is three stops: the label button, the value, Remove. The label
 *  lives on a button rather than an inline radio group precisely so a contact
 *  with four numbers doesn't cost two dozen swipes to walk past. */
function ChannelSection({
  of,
  values,
  onChange,
  onAdd,
}: {
  of: keyof typeof CHANNEL_KINDS;
  values: TypedChannel[];
  onChange: (next: TypedChannel[]) => void;
  onAdd: () => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const spec = CHANNEL_KINDS[of];
  const focus = useListFocusManager(values.length);
  return (
    <View style={styles.field}>
      <Text style={styles.label} accessibilityRole="header">
        {t(spec.legend)}
      </Text>
      {values.length === 0 ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t(spec.empty)}
        </Text>
      ) : (
        values.map((entry, i) => {
          const rowName = `${t(spec.value)} ${i + 1}`;
          return (
            <View key={i} style={styles.addressRow}>
              <ContactLabelButton
                label={entry.label}
                fieldLabel={rowName}
                onChange={(label) =>
                  onChange(values.map((v, j) => (j === i ? { ...v, label } : v)))
                }
              />
              <TextInput
                ref={focus.registerRow(i)}
                style={styles.input}
                value={entry.value}
                onChangeText={(value) =>
                  onChange(values.map((v, j) => (j === i ? { ...v, value } : v)))
                }
                accessibilityLabel={rowName}
                autoCapitalize="none"
                autoCorrect={false}
                keyboardType={spec.keyboard}
              />
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={t(spec.removeAria, { index: i + 1 })}
                onPress={() => {
                  focus.onRemove(i);
                  onChange(values.filter((_, j) => j !== i));
                  sayAfterFocusMoveEverywhere(t(spec.removed, { index: i + 1 }));
                }}
                style={({ pressed }) => [
                  styles.removeButton,
                  pressed && styles.pressed,
                ]}
              >
                <Text style={styles.removeButtonText}>{t(spec.remove)}</Text>
              </Pressable>
            </View>
          );
        })
      )}
      <Pressable
        ref={focus.registerAdd}
        accessibilityRole="button"
        accessibilityLabel={t(spec.add)}
        onPress={() => {
          // `onAdd` is what arms the hook's pending target; without it the
          // count-keyed effect is a no-op, the cursor stays on the button and
          // nothing is spoken — while "Add address" right below this list does
          // move into its new row. Two lists in one screen behaving
          // differently is the bug.
          focus.onAdd();
          onAdd();
        }}
        style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
      >
        <Text style={styles.addButtonText}>{t(spec.add)}</Text>
      </Pressable>
    </View>
  );
}

function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: React.ReactNode;
}) {
  const styles = useThemedStyles(makeStyles);
  return (
    <View style={styles.field}>
      {/* Every field here names itself (a text field with this label, the
          date button, "Geburtstag hinzufügen"), so the visible label is
          hidden from both readers: one stop per field. */}
      <Text style={styles.label} aria-hidden>
        {label}
      </Text>
      {children}
      {/* After the control: with the label hidden, a hint before it would be
          read before the field has a name. */}
      {hint != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {hint}
        </Text>
      )}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 16 },
    field: { gap: 6 },
    pickerRow: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 12,
      flexWrap: 'wrap',
    },
    ghostButton: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
      alignItems: 'center',
    },
    ghostButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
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
    multiline: { minHeight: 88, textAlignVertical: 'top' },
    photo: {
      width: 96,
      height: 96,
      borderRadius: 48,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    photoActions: { flexDirection: 'row', gap: 10, flexWrap: 'wrap' },
    switchRow: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 12,
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    switchLabel: { flex: 1, fontSize: 16, color: c.textPrimary },
    addressRow: {
      gap: 6,
      padding: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    addressHeading: { fontSize: 15, fontWeight: '700', color: c.textPrimary },
    subLabel: { fontSize: 13, fontWeight: '600', color: c.textSecondary },
    removeButton: {
      marginTop: 4,
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
      alignSelf: 'flex-start',
    },
    removeButtonText: { fontSize: 15, fontWeight: '600', color: c.danger },
    addButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    addButtonText: { fontSize: 15, fontWeight: '600', color: c.link },
    pressed: { opacity: 0.7 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    readOnlyBanner: {
      fontSize: 14,
      color: c.textSecondary,
      fontWeight: '600',
      padding: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceSubtle,
    },
  });
