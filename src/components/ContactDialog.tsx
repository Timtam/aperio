import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { getContactPhoto } from '../api/client';
import {
  ADDRESS_LABELS,
  closeEditor,
  CONTACT_LABELS,
  contactFormChanged,
  contactFormOf,
  contactFormWith,
  contactPhotoRefused,
  knownLabel,
  newContactForm,
  pendingEditorNote,
  type Asker,
  type ContactForm,
  type ContactLabel,
  type ContactRows,
  type ContactTold,
  type ContactToSave,
  type NamePart,
  type TypedAddress,
  type TypedChannel,
} from '@aperio/shared';

import type { Contact, ContactPhoto } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { useContactActions } from '../state/useContactActions';
import { useHomes } from '../state/useHomes';
import { useQuestions } from '../state/useQuestions';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { DayField } from './DayField';
import { Modal } from './Modal';
import { ReadOnlyText } from './ReadOnlyText';

/** What the file dialog offers; the core has the last word (`contactPhotoRefused`). */
const PHOTO_TYPES = 'image/jpeg,image/png,image/gif';

/**
 * Contact create / edit dialog (DESIGN.md §10). The core has the form's rules, asks, saves
 * and says what became of it (DESIGN-core-frontends.md §3.36).
 *
 * Emails, phone numbers and websites are multi-valued AND labelled:
 * each one is its own row with a label picker, so a screen reader
 * announces "mobile" before the digits instead of reading four
 * numbers out of one comma-separated field with nothing to tell
 * them apart.
 */
export interface ContactDialogProps {
  isOpen: boolean;
  onClose: () => void;
  contact: Contact | null;
  /** Pre-select this contact list when creating a new contact. */
  defaultListId?: string;
}

/** Its content without the data URI prefix. */
function fileToContactPhoto(file: File): Promise<ContactPhoto> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.onload = () => {
      const result = String(reader.result);
      resolve({ content_type: file.type, data: result.slice(result.indexOf(',') + 1) });
    };
    reader.readAsDataURL(file);
  });
}

export function ContactDialog({
  isOpen,
  onClose,
  contact,
  defaultListId,
}: ContactDialogProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { contactLists, selectedContactListIds } = useCalendarStore();
  const home = useHomes('contacts', contactLists, selectedContactListIds).forNew(defaultListId) ?? '';
  const { invalidateData } = useDialogState();
  const { begin, questionDialog } = useQuestions();
  const actions = useContactActions();
  // What the editor says in place of the form once a save landed in part:
  // saving again would create the contact or group twice (273).
  const { notice, showNotice } = useCloseOnlyNotice();

  const isEdit = contact !== null;
  const firstFieldRef = useRef<HTMLInputElement>(null);

  // View-only when the contact lives in a read-only list (e.g. the
  // EWS Global Address List). The dialog stays open so the user
  // can read every field, but inputs are disabled and the Save /
  // Delete buttons go away. The Cancel button morphs into a
  // Close-only action to match. So does one of a book nobody listed: what
  // the search found there cannot be written to either.
  const viewOnly = useMemo(() => {
    if (!contact) return false;
    const list = contactLists.find((l) => l.id === contact.list_id);
    return list?.read_only ?? contactLists.length > 0;
  }, [contact, contactLists]);

  const [form, setForm] = useState<ContactForm>(() => newContactForm(''));
  const update = useCallback(
    <K extends keyof ContactForm>(key: K, value: ContactForm[K]) =>
      setForm((prev) => ({ ...prev, [key]: value })),
    [],
  );
  /** The name shown follows, until you write that yourself. */
  const setNamePart = (part: NamePart, to: string) =>
    setForm((prev) => contactFormWith(prev, { set: 'name', part, to }));
  const addRow = (of: ContactRows) =>
    setForm((prev) => contactFormWith(prev, { set: 'another', of }));

  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Birthday and anniversary are optional; a native date input can't be reliably
  // emptied by keyboard / screen reader, so an explicit "clear"
  // button wipes it and parks focus back on the (now empty) input.
  const birthdayRef = useRef<HTMLInputElement>(null);
  const anniversaryRef = useRef<HTMLInputElement>(null);
  const clearBirthday = () => {
    update('birthday', null);
    birthdayRef.current?.focus();
    announce(t('dialogs.contact.birthdayCleared'));
  };
  const clearAnniversary = () => {
    update('anniversary', null);
    anniversaryRef.current?.focus();
    announce(t('dialogs.contact.anniversaryCleared'));
  };

  /** The photo as it is stored, once it was read. */
  const [storedPhoto, setStoredPhoto] = useState<ContactPhoto | null>(null);
  /** What saving makes of it; `null` where it stays. */
  const [photoChange, setPhotoChange] = useState<ContactToSave['photo']>(null);
  const photo = photoChange ? photoChange.to : storedPhoto;
  const [photoLoading, setPhotoLoading] = useState(false);
  const [photoError, setPhotoError] = useState<string | null>(null);
  const photoInputRef = useRef<HTMLInputElement>(null);
  const photoButtonRef = useRef<HTMLButtonElement>(null);
  const photoInputId = useId();

  // Live mirrors for the pristine check below — refs, so the hydrate effect
  // reads the CURRENT edits without listing them as deps (which would defeat
  // the guard by re-running on every keystroke).
  const formRef = useRef(form);
  formRef.current = form;
  const photoChangeRef = useRef(photoChange);
  photoChangeRef.current = photoChange;
  // The form this dialog last hydrated to — the pristine baseline. Null until
  // the first hydrate of this open.
  const appliedBaselineRef = useRef<ContactForm | null>(null);
  /** The form it replaced, which may still be the one shown (see the twin in
   *  EventDialog). */
  const replacedFormRef = useRef<ContactForm | null>(null);

  // Reset / hydrate the form whenever the dialog opens or the editing target
  // swaps. Putting focus on the display-name field is the standard treatment —
  // that's almost always the first thing the user wants to type.
  //
  // The book a new contact goes to may become another while the dialog is OPEN, as
  // a background refresh brings the books. Re-hydrating then wiped the user's in-progress edits back to
  // the stored contact, dropped a freshly chosen photo, and yanked focus out of
  // the field being typed back to the display-name input — all with no
  // announcement. So: adopt a fresh form only while the form is still PRISTINE
  // (byte-identical to the last one we applied, no photo change). Once the user
  // has touched anything, their edits win until the dialog closes. Focus and the
  // photo-state reset fire ONLY on the first hydrate of this open, never on an
  // incidental pristine re-run (which must leave focus where the user tabbed).
  useEffect(() => {
    if (!isOpen) {
      appliedBaselineRef.current = null;
      return;
    }
    const nextForm = contact ? contactFormOf(contact) : newContactForm(home);
    const baseline = appliedBaselineRef.current;
    const firstHydrate = baseline === null;
    const pristine =
      firstHydrate ||
      ((formRef.current === replacedFormRef.current ||
        JSON.stringify(formRef.current) === JSON.stringify(baseline)) &&
        photoChangeRef.current === null);
    if (!pristine) return; // user touched the form → their edits win
    appliedBaselineRef.current = nextForm;
    replacedFormRef.current = formRef.current;
    setForm(nextForm);
    setError(null);
    if (firstHydrate) {
      // Reset photo state on a genuine open. We re-fetch below when editing a
      // contact that claims to have one. Skipped on pristine churn re-runs so a
      // loaded photo doesn't blink away.
      setStoredPhoto(null);
      setPhotoChange(null);
      setPhotoError(null);
      setPhotoLoading(false);
      queueMicrotask(() => firstFieldRef.current?.focus());
    }
  }, [isOpen, contact, home]);

  // Lazy photo fetch: only when editing a contact whose listing
  // flag claims it has one. Cancellable so a fast close-then-open
  // doesn't race a stale fetch onto the new dialog.
  useEffect(() => {
    if (!isOpen || !contact || !contact.has_photo) {
      return;
    }
    let cancelled = false;
    setPhotoLoading(true);
    setPhotoError(null);
    getContactPhoto(contact.id, contact.list_id)
      .then((p) => {
        if (cancelled) return;
        setStoredPhoto(p);
        setPhotoLoading(false);
      })
      .catch(() => {
        if (cancelled) return;
        setPhotoError(t('dialogs.contact.photoLoadFailed'));
        setPhotoLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [isOpen, contact, t]);

  const onPickPhoto = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    // Reset the input value so picking the same file twice in a
    // row still fires onChange (a no-op pick wouldn't otherwise
    // surface, leaving the user wondering why the preview
    // didn't update).
    event.target.value = '';
    if (!file) return;
    const refused = contactPhotoRefused(file.type, file.size, t);
    setPhotoError(refused);
    if (refused) return;
    try {
      setPhotoChange({ to: await fileToContactPhoto(file) });
      announce(t('dialogs.contact.photoChosen'));
    } catch (err) {
      setPhotoError(String(err));
    }
  };

  const onRemovePhoto = () => {
    // One that was only chosen is not at the provider yet.
    setPhotoChange(contact?.has_photo ? { to: null } : null);
    setPhotoError(null);
    announce(t('dialogs.contact.photoCleared'));
    // The button goes with the photo.
    requestAnimationFrame(() => photoButtonRef.current?.focus({ preventScroll: true }));
  };

  /** Said and closed, or read first: what stands only in part, or why nothing was written.
   *  The views read again in any case: what lost its answer may have landed (277). */
  const finish = ({ said, stands }: ContactTold) => {
    invalidateData();
    if (stands === 'whole') {
      announce(said);
      onClose();
    } else if (stands === 'partly') {
      showNotice(said);
    } else {
      setError(said);
    }
  };

  const run = async (acting: (asker: Asker) => Promise<ContactTold | null>) => {
    if (submitting) return;
    const asker = begin();
    if (asker === null) return;
    setError(null);
    setSubmitting(true);
    const told = await acting(asker);
    setSubmitting(false);
    if (told !== null) finish(told);
  };

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    void run((asker) => actions.save({ form, contact, photo: photoChange }, asker));
  };

  const onDelete = () => {
    if (contact) void run((asker) => actions.remove(contact, asker));
  };

  // Left while it runs, a move would go on unseen, and what it asks or left behind would
  // never be said.
  const close = () => {
    if (submitting) return;
    const opened = appliedBaselineRef.current;
    // The one of now: a day may have settled in it with the key that closes.
    const isTyped = opened !== null && contactFormChanged(formRef.current, opened);
    const isChanged = photoChange !== null || isTyped;
    closeEditor(isChanged, begin, onClose);
  };

  const dialogTitle = t(
    viewOnly
      ? 'dialogs.contact.viewTitle'
      : isEdit
        ? 'dialogs.contact.editTitle'
        : 'dialogs.contact.createTitle',
  );
  const pendingNote = contact && pendingEditorNote(t, contact, 'contact');

  if (notice) {
    return (
      <CloseOnlyNotice
        title={dialogTitle}
        sentence={notice}
        onClose={onClose}
        className="modal--form modal--contact"
      />
    );
  }

  return (
    <>
      <Modal
        isOpen={isOpen}
        onClose={close}
        title={dialogTitle}
        className="modal--form modal--contact"
        dismissOnBackdrop={false}
      >
        <form className="form" onSubmit={onSubmit}>
          {error && (
            <p role="alert" className="form__error">
              {error}
            </p>
          )}
          {pendingNote && <FocusableNote className="form__hint">{pendingNote}</FocusableNote>}

          {/* A person only: a group keeps no photo, as on the phone (review
              round 17 of #128). */}
          {!form.is_group && (
            <div className="form__field form__field--photo">
              <span className="form__label">
                {t('dialogs.contact.photoSectionLabel')}
              </span>
              <div className="contact-photo">
                {photo ? (
                  <img
                    className="contact-photo__preview"
                    src={`data:${photo.content_type};base64,${photo.data}`}
                    alt={t('dialogs.contact.photoAltSet', {
                      name: form.display_name || t('dialogs.contact.photoNone'),
                    })}
                  />
                ) : (
                  <div
                    className="contact-photo__placeholder"
                    role="img"
                    aria-label={t('dialogs.contact.photoAltNone', {
                      name: form.display_name,
                    })}
                  >
                    {photoLoading
                      ? t('dialogs.contact.photoLoading')
                      : t('dialogs.contact.photoNone')}
                  </div>
                )}
                {!viewOnly && (
                  <div className="contact-photo__actions">
                    <input
                      ref={photoInputRef}
                      id={photoInputId}
                      type="file"
                      accept={PHOTO_TYPES}
                      className="sr-only"
                      onChange={(e) => void onPickPhoto(e)}
                    />
                    <button
                      ref={photoButtonRef}
                      type="button"
                      className="form__action"
                      onClick={() => {
                        // A second photo refused for the same reason is told of again.
                        setPhotoError(null);
                        photoInputRef.current?.click();
                      }}
                      aria-disabled={submitting || photoLoading || undefined}
                    >
                      {photo
                        ? t('dialogs.contact.photoReplace')
                        : t('dialogs.contact.photoChoose')}
                    </button>
                    {photo && (
                      <button
                        type="button"
                        className="form__action"
                        onClick={onRemovePhoto}
                        aria-disabled={submitting || undefined}
                      >
                        {t('dialogs.contact.photoRemove')}
                      </button>
                    )}
                  </div>
                )}
                {photoError && (
                  <p role="alert" className="form__error">
                    {photoError}
                  </p>
                )}
              </div>
            </div>
          )}

          {viewOnly && (
            <p className="form__hint form__hint--note">
              {t('dialogs.contact.readOnlyHint')}
            </p>
          )}

          <label className="form__field">
            <span className="form__label">
              {t('dialogs.contact.displayNameLabel')}
            </span>
            <input
              ref={firstFieldRef}
              type="text"
              value={form.display_name}
              onChange={(e) => update('display_name', e.target.value)}
              autoComplete="off"
              spellCheck={false}
              required
              readOnly={viewOnly}
            />
            {!form.is_group && (
              <span className="form__hint">
                {t('dialogs.contact.displayNameAutoHint')}
              </span>
            )}
          </label>

          {!form.is_group && (
            <>
              <div className="form__row form__row--two">
                <label className="form__field">
                  <span className="form__label">
                    {t('dialogs.contact.givenNameLabel')}
                  </span>
                  <input
                    type="text"
                    value={form.given_name}
                    onChange={(e) => setNamePart('given_name', e.target.value)}
                    autoComplete="given-name"
                    readOnly={viewOnly}
                  />
                </label>
                <label className="form__field">
                  <span className="form__label">
                    {t('dialogs.contact.familyNameLabel')}
                  </span>
                  <input
                    type="text"
                    value={form.family_name}
                    onChange={(e) => setNamePart('family_name', e.target.value)}
                    autoComplete="family-name"
                    readOnly={viewOnly}
                  />
                </label>
              </div>

              {/* Honorific prefix + suffix — the vCard `N` components Apple calls
                  Prefix/Suffix ("Prof. Dr." … "jun."). Beside the name halves,
                  because that is the name they decorate. */}
              <div className="form__row form__row--two">
                <label className="form__field">
                  <span className="form__label">
                    {t('dialogs.contact.namePrefixLabel')}
                  </span>
                  <input
                    type="text"
                    value={form.name_prefix}
                    onChange={(e) => setNamePart('name_prefix', e.target.value)}
                    autoComplete="honorific-prefix"
                    readOnly={viewOnly}
                  />
                </label>
                <label className="form__field">
                  <span className="form__label">
                    {t('dialogs.contact.nameSuffixLabel')}
                  </span>
                  <input
                    type="text"
                    value={form.name_suffix}
                    onChange={(e) => setNamePart('name_suffix', e.target.value)}
                    autoComplete="honorific-suffix"
                    readOnly={viewOnly}
                  />
                </label>
              </div>
            </>
          )}

          <label className="form__field">
            <span className="form__label">
              {t('dialogs.contact.organizationLabel')}
            </span>
            <input
              type="text"
              value={form.organization}
              onChange={(e) => setNamePart('organization', e.target.value)}
              autoComplete="organization"
              readOnly={viewOnly}
            />
          </label>

          {!form.is_group && (
            <>
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.contact.jobTitleLabel')}
                </span>
                <input
                  type="text"
                  value={form.job_title}
                  onChange={(e) => update('job_title', e.target.value)}
                  autoComplete="organization-title"
                  readOnly={viewOnly}
                />
              </label>

              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.contact.departmentLabel')}
                </span>
                <input
                  type="text"
                  value={form.department}
                  onChange={(e) => update('department', e.target.value)}
                  autoComplete="off"
                  readOnly={viewOnly}
                />
              </label>
            </>
          )}

          {!form.is_group && (
            <>
              {(['emails', 'phone_numbers', 'urls'] as const).map((of) => (
                <ChannelFieldset
                  key={of}
                  of={of}
                  values={form[of]}
                  viewOnly={viewOnly}
                  onChange={(next) => update(of, next)}
                  onAdd={() => addRow(of)}
                />
              ))}

              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.contact.birthdayLabel')}
                </span>
                <DayField
                  ref={birthdayRef}
                  value={form.birthday}
                  onChange={(day) => update('birthday', day)}
                  readOnly={viewOnly}
                />
                {!viewOnly && form.birthday && (
                  <button
                    type="button"
                    className="form__inline-clear"
                    onClick={clearBirthday}
                  >
                    {t('dialogs.contact.birthdayClear')}
                  </button>
                )}
              </label>

              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.contact.anniversaryLabel')}
                </span>
                <DayField
                  ref={anniversaryRef}
                  value={form.anniversary}
                  onChange={(day) => update('anniversary', day)}
                  readOnly={viewOnly}
                />
                {!viewOnly && form.anniversary && (
                  <button
                    type="button"
                    className="form__inline-clear"
                    onClick={clearAnniversary}
                  >
                    {t('dialogs.contact.anniversaryClear')}
                  </button>
                )}
              </label>
            </>
          )}

          {viewOnly ? (
            <ReadOnlyText label={t('dialogs.contact.notesLabel')} value={form.notes} />
          ) : (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.contact.notesLabel')}
              </span>
              <textarea
                value={form.notes}
                onChange={(e) => update('notes', e.target.value)}
                rows={3}
              />
            </label>
          )}

          {!form.is_group && (
            <RowsFieldset
              words={ADDRESS_WORDS}
              rows={form.addresses}
              viewOnly={viewOnly}
              onChange={(next) => update('addresses', next)}
              onAdd={() => addRow('addresses')}
            >
              {(row) => <AddressRow {...row} viewOnly={viewOnly} />}
            </RowsFieldset>
          )}

          <label className="form__field form__field--check">
            <input
              type="checkbox"
              checked={form.is_group}
              onChange={(e) => update('is_group', e.target.checked)}
              disabled={viewOnly}
            />
            <span className="form__label">
              {t('dialogs.contact.isGroupLabel')}
            </span>
          </label>

          {form.is_group &&
            (viewOnly ? (
              <ReadOnlyText
                label={t('dialogs.contact.membersLabel')}
                value={form.members}
              />
            ) : (
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.contact.membersLabel')}
                </span>
                <textarea
                  value={form.members}
                  onChange={(e) => update('members', e.target.value)}
                  placeholder={t('dialogs.contact.membersPlaceholder')}
                  rows={5}
                  spellCheck={false}
                />
                <span className="form__hint">
                  {t('dialogs.contact.membersHint')}
                </span>
              </label>
            ))}

          <label className="form__field">
            <span className="form__label">
              {t('dialogs.contact.listLabel')}
            </span>
            <select
              value={form.list_id}
              onChange={(e) => update('list_id', e.target.value)}
              required
              disabled={viewOnly}
            >
              {contactLists.map((l) => (
                <option key={l.id} value={l.id} disabled={l.read_only}>
                  {l.name}
                  {l.read_only ? ` (${t('dialogs.contact.readOnly')})` : ''}
                </option>
              ))}
            </select>
          </label>

          <div className="form__actions">
            <button
              type="button"
              className="form__action"
              onClick={close}
              aria-disabled={submitting || undefined}
            >
              {viewOnly
                ? t('dialogs.contact.close')
                : t('dialogs.contact.cancel')}
            </button>
            {isEdit && !viewOnly && (
              <button
                type="button"
                className="form__action form__action--danger"
                onClick={onDelete}
                aria-disabled={submitting || undefined}
              >
                {t('dialogs.contact.delete')}
              </button>
            )}
            {!viewOnly && (
              <button
                type="submit"
                className="form__action form__action--primary"
                aria-disabled={submitting || undefined}
              >
                {isEdit
                  ? t('dialogs.contact.save')
                  : t('dialogs.contact.create')}
              </button>
            )}
          </div>
        </form>
      </Modal>

      {questionDialog}
    </>
  );
}

/** What a list of rows calls itself, and what is said of one that went. */
interface RowsWords {
  legend: string;
  empty: string;
  add: string;
  remove: string;
  removeAria: string;
  removed: string;
}

const ADDRESS_WORDS: RowsWords = {
  legend: 'dialogs.contact.addressesLabel',
  empty: 'dialogs.contact.addressesEmpty',
  add: 'dialogs.contact.addressAdd',
  remove: 'dialogs.contact.addressRemove',
  removeAria: 'dialogs.contact.addressRemoveAria',
  removed: 'dialogs.contact.addressRemoved',
};

/** The three labelled channel kinds, and the i18n keys + input semantics that
 *  differ between them. Everything else about a row is identical, so they
 *  share one component instead of three near-copies. */
const CHANNEL_KINDS = {
  emails: {
    legend: 'dialogs.contact.emailsLabel',
    empty: 'dialogs.contact.emailsEmpty',
    add: 'dialogs.contact.emailAdd',
    valueFor: 'dialogs.contact.emailValueFor',
    removed: 'dialogs.contact.emailRemoved',
    remove: 'dialogs.contact.emailRemove',
    removeAria: 'dialogs.contact.emailRemoveAria',
    inputMode: 'email',
  },
  phone_numbers: {
    legend: 'dialogs.contact.phoneNumbersLabel',
    empty: 'dialogs.contact.phonesEmpty',
    add: 'dialogs.contact.phoneAdd',
    valueFor: 'dialogs.contact.phoneValueFor',
    removed: 'dialogs.contact.phoneRemoved',
    remove: 'dialogs.contact.phoneRemove',
    removeAria: 'dialogs.contact.phoneRemoveAria',
    inputMode: 'tel',
  },
  urls: {
    legend: 'dialogs.contact.urlsLabel',
    empty: 'dialogs.contact.urlsEmpty',
    add: 'dialogs.contact.urlAdd',
    valueFor: 'dialogs.contact.urlValueFor',
    removed: 'dialogs.contact.urlRemoved',
    remove: 'dialogs.contact.urlRemove',
    removeAria: 'dialogs.contact.urlRemoveAria',
    inputMode: 'url',
  },
} as const satisfies Record<string, RowsWords & { valueFor: string; inputMode: string }>;

type ChannelKind = keyof typeof CHANNEL_KINDS;

/** One of the rows, for what shows it. */
interface RowOf<T> {
  index: number;
  row: T;
  /** `null` where nothing can be changed. */
  removeButton: ReactNode;
  onChange: (next: T) => void;
}

/** Rows of one kind with an Add button below: channels and postal addresses alike. */
function RowsFieldset<T>({
  words,
  rows,
  viewOnly,
  onChange,
  onAdd,
  children,
}: {
  words: RowsWords;
  rows: T[];
  viewOnly: boolean;
  onChange: (next: T[]) => void;
  onAdd: () => void;
  children: (row: RowOf<T>) => ReactNode;
}) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const addRef = useRef<HTMLButtonElement | null>(null);
  /** How many rows went. Those left are made anew then: each keeps what its label field
   *  shows, and moves up into the place of another. */
  const [gone, setGone] = useState(0);

  /**
   * Take a row out, then put focus somewhere real.
   *
   * Remove lives inside the row it deletes, so activating it unmounts the
   * element focus is standing on. Focus falls to `<body>`, NVDA drops out of
   * the dialog's application mode, and Escape and Tab go dead while the dialog
   * is still open — the failure `Modal`'s own comment says its last-resort
   * recovery frame cannot fix, and that call sites must handle. The rAF runs
   * after the removal commits and before that frame, so this informed repark
   * wins. Add is always mounted, which makes it the one safe landing spot.
   *
   * The announcement is the other half: nothing else tells a screen-reader
   * user the row is gone.
   */
  const removeAt = (idx: number) => {
    onChange(rows.filter((_, i) => i !== idx));
    setGone((count) => count + 1);
    announce(t(words.removed, { index: idx + 1 }));
    requestAnimationFrame(() => addRef.current?.focus({ preventScroll: true }));
  };

  return (
    <fieldset className="form__field">
      <legend className="form__label">{t(words.legend)}</legend>
      {rows.length === 0 ? (
        <p className="form__hint">{t(words.empty)}</p>
      ) : (
        <ul className="form__address-list">
          {rows.map((row, index) => (
            <li key={`${gone}-${index}`} className="form__address-row">
              {children({
                index,
                row,
                removeButton: viewOnly ? null : (
                  <button
                    type="button"
                    className="form__action"
                    onClick={() => removeAt(index)}
                    aria-label={t(words.removeAria, { index: index + 1 })}
                  >
                    {t(words.remove)}
                  </button>
                ),
                onChange: (next) => onChange(rows.map((other, i) => (i === index ? next : other))),
              })}
            </li>
          ))}
        </ul>
      )}
      {!viewOnly && (
        <button ref={addRef} type="button" className="form__action" onClick={onAdd}>
          {t(words.add)}
        </button>
      )}
    </fieldset>
  );
}

/** What a row is for: one of the words `offered`, none, or one of your own, with the
 *  button that removes the row beside it.
 *
 *  The custom option is not decoration — CardDAV and Google both store the
 *  user's own word, and a contact that arrives with "Ferienhaus" on a number
 *  must be editable without that word silently becoming "other" on save. */
function RowLabel({
  name,
  label,
  offered,
  viewOnly,
  removeButton,
  onChange,
}: {
  name: string;
  /** Empty where it has none. */
  label: string;
  offered: readonly ContactLabel[];
  viewOnly: boolean;
  removeButton: ReactNode;
  onChange: (next: string) => void;
}) {
  const { t } = useTranslation();
  const named = knownLabel(label);
  const known = named && offered.includes(named) ? named : null;

  /**
   * Whether the free-text field is showing, held as STATE rather than derived
   * from the label.
   *
   * Derived, it had two failures. Typing "Faxgerät" into it flipped `known` to
   * `fax` after three keystrokes: the input the caret was in unmounted
   * mid-word, the rest of the typing went nowhere, focus fell to `<body>`, and
   * the label silently became the picker entry "Fax". And on any row that
   * already carried a known label, picking "Custom…" seeded the field with
   * that same known word, so the mode never engaged — the option was inert.
   */
  const [isCustom, setIsCustom] = useState(label !== '' && known === null);
  return (
    <>
      <div className="form__address-row-header">
        <label className="form__field">
          <span className="form__label">{name}</span>
          <select
            value={isCustom ? '__custom__' : (known ?? '')}
            onChange={(e) => {
              const next = e.target.value;
              const isOwn = next === '__custom__';
              setIsCustom(isOwn);
              // A word of the list is a slot name, not something to seed a
              // free-text field with.
              if (!isOwn) onChange(next);
              else if (known) onChange('');
            }}
            disabled={viewOnly}
          >
            <option value="">{t('dialogs.contact.channelLabelNone')}</option>
            {offered.map((word) => (
              <option key={word} value={word}>
                {t(`dialogs.contact.channelLabel.${word}`)}
              </option>
            ))}
            <option value="__custom__">{t('dialogs.contact.channelLabelCustom')}</option>
          </select>
        </label>
        {removeButton}
      </div>
      {isCustom && (
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.channelLabelCustomValue')}
          </span>
          <input
            type="text"
            value={label}
            onChange={(e) => onChange(e.target.value)}
            readOnly={viewOnly}
            autoComplete="off"
          />
        </label>
      )}
    </>
  );
}

/** One list of labelled values — emails, phones or websites. */
function ChannelFieldset({
  of,
  values,
  viewOnly,
  onChange,
  onAdd,
}: {
  of: ChannelKind;
  values: TypedChannel[];
  viewOnly: boolean;
  onChange: (next: TypedChannel[]) => void;
  onAdd: () => void;
}) {
  const { t } = useTranslation();
  const kind = CHANNEL_KINDS[of];
  return (
    <RowsFieldset words={kind} rows={values} viewOnly={viewOnly} onChange={onChange} onAdd={onAdd}>
      {({ index, row, removeButton, onChange }) => (
        <>
          <RowLabel
            name={t('dialogs.contact.channelLabelFor', { index: index + 1 })}
            label={row.label}
            offered={CONTACT_LABELS}
            viewOnly={viewOnly}
            removeButton={removeButton}
            onChange={(label) => onChange({ ...row, label })}
          />
          <label className="form__field">
            {/* The row number belongs in the name: three phone fields all called
                "Phone number" leave a screen-reader user with no way to tell
                which one they have tabbed back into. Same shape the mobile
                editor uses. */}
            <span className="form__label">{t(kind.valueFor, { index: index + 1 })}</span>
            <input
              // Deliberately `text` with an inputMode hint rather than
              // type="url"/"email". Those types make the browser refuse to submit
              // the whole form for a website typed without a scheme — with no
              // error the dialog controls, so a screen-reader user hears Save do
              // nothing and cannot find out why. The mobile editor accepts the
              // same input, and the two must agree on what is savable.
              type="text"
              inputMode={kind.inputMode}
              value={row.value}
              onChange={(e) => onChange({ ...row, value: e.target.value })}
              readOnly={viewOnly}
              autoComplete="off"
              spellCheck={false}
            />
          </label>
        </>
      )}
    </RowsFieldset>
  );
}

function AddressRow({
  index,
  row: address,
  removeButton,
  viewOnly,
  onChange,
}: RowOf<TypedAddress> & { viewOnly: boolean }) {
  const { t } = useTranslation();
  const update = (key: keyof TypedAddress, value: string) => onChange({ ...address, [key]: value });
  return (
    <>
      <RowLabel
        name={t('dialogs.contact.addressLabel', { index: index + 1 })}
        label={address.label}
        offered={ADDRESS_LABELS}
        viewOnly={viewOnly}
        removeButton={removeButton}
        onChange={(label) => update('label', label)}
      />
      {viewOnly ? (
        <ReadOnlyText label={t('dialogs.contact.addressStreet')} value={address.street} />
      ) : (
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.addressStreet')}
          </span>
          <textarea
            value={address.street}
            onChange={(e) => update('street', e.target.value)}
            rows={2}
          />
        </label>
      )}
      <div className="form__address-row-grid">
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.addressPostalCode')}
          </span>
          <input
            type="text"
            value={address.postal_code}
            onChange={(e) => update('postal_code', e.target.value)}
            readOnly={viewOnly}
            autoComplete="postal-code"
          />
        </label>
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.addressCity')}
          </span>
          <input
            type="text"
            value={address.city}
            onChange={(e) => update('city', e.target.value)}
            readOnly={viewOnly}
            autoComplete="address-level2"
          />
        </label>
      </div>
      <div className="form__address-row-grid">
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.addressRegion')}
          </span>
          <input
            type="text"
            value={address.region}
            onChange={(e) => update('region', e.target.value)}
            readOnly={viewOnly}
            autoComplete="address-level1"
          />
        </label>
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.addressCountry')}
          </span>
          <input
            type="text"
            value={address.country}
            onChange={(e) => update('country', e.target.value)}
            readOnly={viewOnly}
            autoComplete="country-name"
          />
        </label>
      </div>
    </>
  );
}
