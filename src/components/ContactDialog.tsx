import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  contactLosses as apiContactLosses,
  createContact as apiCreateContact,
  deleteContact as apiDeleteContact,
  deleteContactPhoto as apiDeleteContactPhoto,
  getContactPhoto as apiGetContactPhoto,
  setContactPhoto as apiSetContactPhoto,
  updateContact as apiUpdateContact,
} from '../api/client';
import {
  CONTACT_LABELS,
  contactLossQuestion,
  type ContactLossQuestion,
  contactOriginalSentence,
  type ContactValue,
  deletedOrWaiting,
  deriveDisplayName,
  eventWriteFailureReason,
  eventWriteLeftover,
  fromContactValues,
  isToBeCreated,
  type ContactLabel,
  knownLabel,
  parseDayKey,
  pendingEditorNote,
  toContactValues,
  withWaiting,
  writeAfterLanded,
  writeErrorMessage,
} from '@aperio/shared';

import type { Contact, ContactAddress, ContactPhoto } from '../api/types';
import { useDateFormat } from '../intl/dateFormat';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { ConfirmDialog } from './ConfirmDialog';
import { Modal } from './Modal';
import { ReadOnlyText } from './ReadOnlyText';

/** File-size cap for an uploaded avatar. Five megabytes is what
 *  every CardDAV / Exchange server we target accepts comfortably
 *  — pushing past it tends to surface as `ErrorRequestStreamTooLarge`
 *  on EWS or a 413 from Nextcloud. We enforce in the dialog so the
 *  failure mode is a clear inline error rather than a backend
 *  round-trip that comes back red. */
const MAX_PHOTO_BYTES = 5 * 1024 * 1024;

/** MIME types the upload widget accepts. Matches what every
 *  CardDAV and EWS implementation reliably round-trips; HEIC/HEIF
 *  (Apple's default) we deliberately exclude — Outlook can't
 *  render it, and re-encoding browser-side would mean shipping a
 *  decoder. */
const ALLOWED_PHOTO_TYPES = ['image/jpeg', 'image/png', 'image/gif'];

/**
 * Contact create / edit dialog (DESIGN.md §10).
 *
 * Emails, phone numbers and websites are multi-valued AND labelled:
 * each one is its own row with a label picker, so a screen reader
 * announces "mobile" before the digits instead of reading four
 * numbers out of one comma-separated field with nothing to tell
 * them apart. Providers that carry a free label (CardDAV, Google)
 * keep whatever word the user types; the rest map it onto the
 * nearest slot they have.
 *
 * Save dispatches `create_contact` (new) or `update_contact`
 * (edit); a `Delete` button in the footer drops the row outright
 * with a single confirmation step. All paths bump `dataVersion`
 * via the dialog provider's auto-invalidate, so the list view
 * re-renders without each caller having to remember.
 */
export interface ContactDialogProps {
  isOpen: boolean;
  onClose: () => void;
  contact: Contact | null;
  /** Pre-select this contact list when creating a new contact. */
  defaultListId?: string;
}

interface FormState {
  listId: string;
  displayName: string;
  givenName: string;
  familyName: string;
  namePrefix: string;
  nameSuffix: string;
  organization: string;
  jobTitle: string;
  department: string;
  /** Labelled channels, one row each. Kept structured (rather than
   *  comma-separated as they were) because a label per value has
   *  nowhere to live in a flat string. */
  emails: ContactValue[];
  phoneNumbers: ContactValue[];
  urls: ContactValue[];
  birthday: string;
  anniversary: string;
  notes: string;
  /** Toggles distribution-list mode. When true, the dialog hides
   *  person-only fields (given/family/birthday/phone) and surfaces
   *  the member textarea instead. Stored separately from
   *  `membersText` so toggling off and on doesn't wipe whatever
   *  the user already typed. */
  isGroup: boolean;
  /** One member per line, `Name <email@example.com>` style — same
   *  RFC 2822 shape mail clients have trained users on. Bare
   *  email addresses are also accepted; the name defaults to null
   *  on parse. */
  membersText: string;
  /** Postal addresses (vCard ADR). Each entry is a
   *  flat record edited via a repeating-row sub-form. We keep
   *  them structured in the form state (rather than CSV-shaped
   *  like emails) because addresses have six sub-fields per row
   *  and packing them into one string would force the user to
   *  hand-format vCard ADR semicolons. */
  addresses: ContactAddress[];
}

function emptyForm(): FormState {
  return {
    listId: '',
    displayName: '',
    givenName: '',
    familyName: '',
    namePrefix: '',
    nameSuffix: '',
    organization: '',
    jobTitle: '',
    department: '',
    emails: [],
    phoneNumbers: [],
    urls: [],
    birthday: '',
    anniversary: '',
    notes: '',
    isGroup: false,
    membersText: '',
    addresses: [],
  };
}

function fromContact(c: Contact): FormState {
  return {
    listId: c.list_id,
    displayName: c.display_name,
    givenName: c.given_name ?? '',
    familyName: c.family_name ?? '',
    namePrefix: c.name_prefix ?? '',
    nameSuffix: c.name_suffix ?? '',
    organization: c.organization ?? '',
    jobTitle: c.job_title ?? '',
    department: c.department ?? '',
    emails: toContactValues(c.emails),
    phoneNumbers: toContactValues(c.phone_numbers),
    urls: toContactValues(c.urls),
    birthday: c.birthday ?? '',
    anniversary: c.anniversary ?? '',
    notes: c.notes ?? '',
    isGroup: c.members !== null,
    membersText: (c.members ?? [])
      .map((m) =>
        m.name && m.name.trim()
          ? `${m.name.trim()} <${m.email}>`
          : m.email,
      )
      .join('\n'),
    // Defensive against backends that don't yet return the field
    // (older Aperio versions on the read side); normalise to []
    // so the editor doesn't blow up on undefined.
    addresses: (c.addresses ?? []).map((a) => ({ ...a })),
  };
}

/** Drop empty address rows + serialise the form-state shape into
 *  the wire `ContactAddress`. Empty fields collapse to `null` so
 *  the backend can `skip_serializing_if` them and we don't write
 *  literal empty strings to vCard ADR / Graph PhysicalAddress
 *  slots (those would round-trip as "" rather than "absent",
 *  showing up as confusing artefacts in the editor on re-open).
 *
 *  An address row is dropped entirely if every field — including
 *  the label — is blank. We don't make the user click a "remove"
 *  button to clean up a row they never filled. */
function sanitiseAddresses(rows: ContactAddress[]): ContactAddress[] {
  return rows
    .map((a) => ({
      label: a.label?.trim() || null,
      street: a.street?.trim() || null,
      city: a.city?.trim() || null,
      region: a.region?.trim() || null,
      postal_code: a.postal_code?.trim() || null,
      country: a.country?.trim() || null,
    }))
    .filter(
      (a) =>
        a.street !== null ||
        a.city !== null ||
        a.region !== null ||
        a.postal_code !== null ||
        a.country !== null,
    );
}

/** Parse the multi-line members textarea into structured
 *  GroupMember records. Each non-empty line is either
 *  `Name <email>` (CN preserved) or a bare `email` (name = null).
 *  Lines without an `@` are skipped — the picker needs an email
 *  to be useful. */
function parseMembers(raw: string): { name: string | null; email: string }[] {
  const out: { name: string | null; email: string }[] = [];
  for (const line of raw.split('\n')) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const angle = trimmed.match(/^(.*?)\s*<\s*([^>]+?)\s*>\s*$/);
    if (angle) {
      const name = angle[1].trim();
      const email = angle[2].trim();
      if (email.includes('@')) {
        out.push({ name: name || null, email });
      }
      continue;
    }
    if (trimmed.includes('@')) {
      out.push({ name: null, email: trimmed });
    }
  }
  return out;
}

/** Read a `File` into the base64 `ContactPhoto` shape the
 *  backend expects. We strip the data URI prefix so what travels
 *  is just the base64 body — the Rust side's custom serde
 *  deserialises that into `Vec<u8>`. */
function fileToContactPhoto(file: File): Promise<ContactPhoto> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.onload = () => {
      const result = reader.result;
      if (typeof result !== 'string') {
        reject(new Error('FileReader returned non-string result'));
        return;
      }
      const comma = result.indexOf(',');
      const b64 = comma >= 0 ? result.slice(comma + 1) : result;
      resolve({ content_type: file.type, data: b64 });
    };
    reader.readAsDataURL(file);
  });
}

/** Render a `ContactPhoto` as a `data:` URL the browser can paint
 *  into an `<img>`. Falls back to an empty string for nullish
 *  inputs so callers can pass it through unconditionally. */
function photoToDataUrl(photo: ContactPhoto | null): string {
  if (!photo) return '';
  return `data:${photo.content_type};base64,${photo.data}`;
}

export function ContactDialog({
  isOpen,
  onClose,
  contact,
  defaultListId,
}: ContactDialogProps) {
  const { t } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const { contactLists } = useCalendarStore();
  const { invalidateData } = useDialogState();
  // What the editor says in place of the form once a save landed in part:
  // saving again would create the contact or group twice (273).
  const { notice, showNotice } = useCloseOnlyNotice();

  const isEdit = contact !== null;
  const titleId = useId();
  const firstFieldRef = useRef<HTMLInputElement>(null);

  // Editable contact lists only — read-only books appear in the
  // dropdown grayed out so the user can see them, but new contacts
  // can't land there. Edited contacts stay in their list even if
  // the list is read-only (we don't surface the dropdown for those
  // on the create side, but the existing list_id is preserved).
  const writableLists = useMemo(
    () => contactLists.filter((l) => !l.read_only),
    [contactLists],
  );

  // View-only when the contact lives in a read-only list (e.g. the
  // EWS Global Address List). The dialog stays open so the user
  // can read every field, but inputs are disabled and the Save /
  // Delete buttons go away. The Cancel button morphs into a
  // Close-only action to match.
  const viewOnly = useMemo(() => {
    if (!contact) return false;
    const list = contactLists.find((l) => l.id === contact.list_id);
    return list?.read_only ?? false;
  }, [contact, contactLists]);

  // Default list resolution chain:
  //   1. Editing → the contact's own list_id (locked, see below).
  //   2. Caller-provided `defaultListId` if it's writable.
  //   3. First writable list (typically `local-default-contacts`).
  //   4. Fallback: first list overall (would be a misconfiguration —
  //      no writable lists at all — but better than blank state).
  const resolveDefaultListId = useCallback((): string => {
    if (contact) return contact.list_id;
    if (defaultListId && writableLists.some((l) => l.id === defaultListId)) {
      return defaultListId;
    }
    return writableLists[0]?.id ?? contactLists[0]?.id ?? '';
  }, [contact, defaultListId, writableLists, contactLists]);

  const [form, setForm] = useState<FormState>(emptyForm);
  const [submitting, setSubmitting] = useState(false);
  // Asked before a contact goes to a book that cannot keep all of it.
  const [moveAsk, setMoveAsk] = useState<ContactLossQuestion | null>(null);
  const bookName = useCallback(
    (id: string) => contactLists.find((list) => list.id === id)?.name,
    [contactLists],
  );
  const sayDay = useCallback(
    (key: string) => {
      const day = parseDayKey(key);
      return day ? fmt.format(day, 'PPP') : key;
    },
    [fmt],
  );

  // Editing a NAME PART keeps the display name composed from the parts — but
  // only while the current display name still IS that composition (or empty):
  // the moment the user types their own, the comparison fails and the
  // automation stands down until the field is cleared again. The Outlook
  // shape; Apple/Google compose outright (see shared/contactName.ts). Loaded
  // contacts join in naturally — a stored name that equals its own derivation
  // keeps following the parts, any other stays untouched.
  const applyNamePart = useCallback((patch: Partial<FormState>) => {
    setForm((p) => {
      const next = { ...p, ...patch };
      if (p.isGroup) return next;
      const partsOf = (f: FormState) => ({
        namePrefix: f.namePrefix,
        givenName: f.givenName,
        familyName: f.familyName,
        nameSuffix: f.nameSuffix,
        organization: f.organization,
      });
      const prevAuto = deriveDisplayName(partsOf(p));
      if (p.displayName.trim() === '' || p.displayName === prevAuto) {
        next.displayName = deriveDisplayName(partsOf(next));
      }
      return next;
    });
  }, []);
  const [error, setError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  // Birthday is optional; a native date input can't be reliably
  // emptied by keyboard / screen reader, so an explicit "clear"
  // button wipes it and parks focus back on the (now empty) input.
  const birthdayRef = useRef<HTMLInputElement>(null);
  const clearBirthday = useCallback(() => {
    setForm((p) => ({ ...p, birthday: '' }));
    birthdayRef.current?.focus();
    announce(t('dialogs.contact.birthdayCleared'));
  }, [announce, t]);
  // Photo state. `photo` is the bytes currently held in the
  // dialog (either freshly chosen by the user or fetched from
  // the server on open); `photoLoading` is the in-flight fetch
  // indicator. `photoDirty` flips when the user picks a new
  // photo OR removes the existing one, telling the save handler
  // to issue the set / delete round-trip in addition to the
  // contact update.
  const [photo, setPhoto] = useState<ContactPhoto | null>(null);
  const [photoLoading, setPhotoLoading] = useState(false);
  const [photoDirty, setPhotoDirty] = useState(false);
  const [photoError, setPhotoError] = useState<string | null>(null);
  const photoInputRef = useRef<HTMLInputElement>(null);
  const photoInputId = useId();

  // Live mirrors for the pristine check below — refs, so the hydrate effect
  // reads the CURRENT edits without listing them as deps (which would defeat
  // the guard by re-running on every keystroke).
  const formRef = useRef(form);
  formRef.current = form;
  const photoDirtyRef = useRef(photoDirty);
  photoDirtyRef.current = photoDirty;
  // The form this dialog last hydrated to — the pristine baseline. Null until
  // the first hydrate of this open.
  const appliedBaselineRef = useRef<FormState | null>(null);
  /** The form it replaced, which may still be the one shown (see the twin in
   *  EventDialog). */
  const replacedFormRef = useRef<FormState | null>(null);

  // Reset / hydrate the form whenever the dialog opens or the editing target
  // swaps. Putting focus on the display-name field is the standard treatment —
  // that's almost always the first thing the user wants to type.
  //
  // `resolveDefaultListId` re-derives while the dialog is OPEN whenever its memo
  // inputs churn identity — routinely on every background contact_lists catalog
  // refresh (CacheSyncListener → refreshContactLists rebuilds writableLists +
  // contactLists). Re-hydrating then wiped the user's in-progress edits back to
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
    const nextForm: FormState = contact
      ? fromContact(contact)
      : { ...emptyForm(), listId: resolveDefaultListId() };
    const baseline = appliedBaselineRef.current;
    const firstHydrate = baseline === null;
    const pristine =
      firstHydrate ||
      ((formRef.current === replacedFormRef.current ||
        JSON.stringify(formRef.current) === JSON.stringify(baseline)) &&
        !photoDirtyRef.current);
    if (!pristine) return; // user touched the form → their edits win
    appliedBaselineRef.current = nextForm;
    replacedFormRef.current = formRef.current;
    setForm(nextForm);
    setError(null);
    setConfirmDelete(false);
    if (firstHydrate) {
      // Reset photo state on a genuine open. We re-fetch below when editing a
      // contact that claims to have one. Skipped on pristine churn re-runs so a
      // loaded photo doesn't blink away.
      setPhoto(null);
      setPhotoDirty(false);
      setPhotoError(null);
      setPhotoLoading(false);
      queueMicrotask(() => firstFieldRef.current?.focus());
    }
  }, [isOpen, contact, resolveDefaultListId]);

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
    apiGetContactPhoto(contact.id, contact.list_id)
      .then((p) => {
        if (cancelled) return;
        setPhoto(p);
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

  const onPickPhoto = useCallback(
    async (event: ChangeEvent<HTMLInputElement>) => {
      const file = event.target.files?.[0];
      // Reset the input value so picking the same file twice in a
      // row still fires onChange (a no-op pick wouldn't otherwise
      // surface, leaving the user wondering why the preview
      // didn't update).
      event.target.value = '';
      if (!file) return;
      if (!ALLOWED_PHOTO_TYPES.includes(file.type)) {
        setPhotoError(t('dialogs.contact.photoUnsupportedType'));
        return;
      }
      if (file.size > MAX_PHOTO_BYTES) {
        setPhotoError(
          t('dialogs.contact.photoTooLarge', {
            limit: `${MAX_PHOTO_BYTES / (1024 * 1024)} MB`,
          }),
        );
        return;
      }
      try {
        const next = await fileToContactPhoto(file);
        setPhoto(next);
        setPhotoDirty(true);
        setPhotoError(null);
      } catch (err) {
        setPhotoError(String(err));
      }
    },
    [t],
  );

  const onRemovePhoto = useCallback(() => {
    setPhoto(null);
    setPhotoDirty(true);
    setPhotoError(null);
  }, []);

  const save = useCallback(
    async (mayLose: boolean) => {
      const name = form.displayName.trim();
      if (!name) {
        setError(t('dialogs.contact.displayNameRequired'));
        return;
      }
      if (!form.listId) {
        setError(t('dialogs.contact.listRequired'));
        return;
      }
      setSubmitting(true);
      setError(null);

      // Group payload differs from a person payload: when the user
      // marked this contact as a distribution list, we wipe the
      // person-only fields (given/family/birthday/phone) and emit
      // the parsed members array. The backend uses the non-null
      // `members` marker to route the row into the right wire
      // shape (`<t:DistributionList>` on EWS, `KIND:group` on
      // CardDAV, the `members` JSON column on local SQLite).
      const cleanedAddresses = sanitiseAddresses(form.addresses);
      const payload = form.isGroup
        ? {
            display_name: name,
            given_name: null,
            family_name: null,
            name_prefix: null,
            name_suffix: null,
            organization: form.organization.trim() || null,
            job_title: null,
            department: null,
            emails: [],
            phone_numbers: [],
            urls: [],
            birthday: null,
            anniversary: null,
            notes: form.notes.trim() || null,
            // Groups don't model postal addresses (vCard `KIND:group`
            // doesn't carry ADR semantics, and EWS distribution
            // lists don't either) — drop them on save so the
            // round-trip doesn't surface ghost empty rows.
            addresses: [],
            members: parseMembers(form.membersText),
          }
        : {
            display_name: name,
            given_name: form.givenName.trim() || null,
            family_name: form.familyName.trim() || null,
            name_prefix: form.namePrefix.trim() || null,
            name_suffix: form.nameSuffix.trim() || null,
            organization: form.organization.trim() || null,
            job_title: form.jobTitle.trim() || null,
            department: form.department.trim() || null,
            emails: fromContactValues(form.emails),
            phone_numbers: fromContactValues(form.phoneNumbers),
            urls: fromContactValues(form.urls),
            birthday: form.birthday || null,
            anniversary: form.anniversary || null,
            notes: form.notes.trim() || null,
            addresses: cleanedAddresses,
            members: null,
          };

      try {
        if (contact) {
          // Photo: only round-trip the change when it actually
          // moved. The non-photo `update_contact` path explicitly
          // does NOT touch photo storage, so untouched photos
          // survive the field update without us doing anything.
          const photoMoved = photoDirty && !form.isGroup;
          const edited = {
            ...contact,
            ...payload,
            list_id: form.listId,
            // Bump updated_at locally so optimistic UIs (none yet,
            // but the cache pattern across the app would notice)
            // can compare timestamps; the backend overwrites this
            // with its own clock anyway.
            updated_at: new Date().toISOString(),
          };
          const isMoved = form.listId !== contact.list_id;
          if (isMoved && !mayLose) {
            const losses = await apiContactLosses(edited, contact);
            const book = bookName(form.listId) ?? form.listId;
            const question = contactLossQuestion({ name, book, losses }, t, sayDay);
            if (question) {
              setMoveAsk(question);
              return;
            }
          }
          const changePhoto = (id: string, listId: string) =>
            photo ? apiSetContactPhoto(id, photo, listId) : apiDeleteContactPhoto(id, listId);
          let photoFailed: unknown = null;
          const saved = await apiUpdateContact(
            edited,
            contact,
            photoMoved ? { to: photo } : null,
          );
          const left = contactOriginalSentence(saved, bookName, t);
          if (left) {
            invalidateData();
            showNotice(left);
            return;
          }
          // On this device alone a contact keeps its id in another book.
          const isCopy = isMoved && saved.id !== contact.id;
          const updated = t('dialogs.contact.updated', { name: payload.display_name });
          const said = await withWaiting(updated, [saved], t);
          if (photoMoved) {
            const change = () => changePhoto(saved.id, form.listId);
            if (isToBeCreated(saved) || isCopy) {
              // The save took it along: it goes out with the contact.
            } else if (saved.pending == null) {
              // The contact itself was saved: a photo the provider turned away
              // never reads as "nothing was changed" (decision 277).
              await writeAfterLanded('photo', change);
            } else {
              // The contact waits, which its photo cannot: nothing is at the
              // provider yet, so nothing is "saved in part" either.
              await change().catch((err: unknown) => {
                photoFailed = err;
              });
            }
            if (photoFailed != null) {
              invalidateData();
              const reason = eventWriteFailureReason(photoFailed, t);
              showNotice(`${said} ${t('dialogs.contact.photoNotChanged', { reason })}`);
              return;
            }
            const done = photo
              ? 'dialogs.contact.photoUpdated'
              : 'dialogs.contact.photoRemoved';
            announce(t(done, { name: payload.display_name }));
          }
          announce(said);
        } else {
          // Create path: the inline `photo` field on NewContact
          // lets the adapter write the avatar in the same logical
          // operation (one local INSERT, one EWS CreateItem +
          // CreateAttachment, one CardDAV PUT with PHOTO embedded).
          const created = await apiCreateContact({
            list_id: form.listId,
            contact: {
              ...payload,
              // A person only — a group keeps no photo. Mirrors the phone.
              photo: form.isGroup ? null : photo,
            },
          });
          // A provider that stores the photo in a step of its own (Google)
          // keeps the contact when that step fails, and says so by the row
          // it returns: said, and only closed (273).
          if (!form.isGroup && photo && !created.has_photo) {
            invalidateData();
            showNotice(
              t('dialogs.contact.createdWithoutPhoto', {
                name: payload.display_name,
              }),
            );
            return;
          }
          const said = t('dialogs.contact.created', { name: payload.display_name });
          announce(await withWaiting(said, [created], t));
        }
        invalidateData();
        onClose();
      } catch (err) {
        // A contact or group that stands without one of its steps — a
        // group's members (273): said in place of the form, which only
        // closes, and the data reloads.
        const left = eventWriteLeftover(err);
        if (left) {
          invalidateData();
          // The rest of one still to be created waits here: there is nothing to
          // look up at the provider.
          const isPhoto = left.step === 'photo' && contact != null && isToBeCreated(contact);
          const reason = left.cause && isPhoto ? eventWriteFailureReason(left.cause, t) : null;
          const saved = t('dialogs.contact.updated', { name: payload.display_name });
          showNotice(
            reason
              ? `${saved} ${t('dialogs.contact.photoNotChanged', { reason })}`
              : writeErrorMessage(err, t),
          );
          return;
        }
        setError(writeErrorMessage(err, t));
      } finally {
        setSubmitting(false);
      }
    },
    [
      form,
      contact,
      photo,
      photoDirty,
      t,
      announce,
      bookName,
      invalidateData,
      onClose,
      sayDay,
      showNotice,
    ],
  );

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (submitting) return;
    void save(false);
  };

  const performDelete = useCallback(async () => {
    if (!contact) return;
    setSubmitting(true);
    setError(null);
    try {
      const shown = await apiDeleteContact(contact.id, contact.list_id);
      const said = t('dialogs.contact.deleted', { name: contact.display_name });
      announce(await deletedOrWaiting(said, shown, t));
      invalidateData();
      onClose();
    } catch (err) {
      // A delete whose answer was lost may have landed: the views read again
      // (277); the dialog stays to say it.
      invalidateData();
      setError(writeErrorMessage(err, t));
    } finally {
      setSubmitting(false);
    }
  }, [contact, t, announce, invalidateData, onClose]);

  // Left while it runs, a move would go on unseen, and what it asks or left behind would
  // never be said.
  const close = () => {
    if (!submitting) onClose();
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
          {!form.isGroup && (
            <div className="form__field form__field--photo">
              <span className="form__label">
                {t('dialogs.contact.photoSectionLabel')}
              </span>
              <div className="contact-photo">
                {photo ? (
                  <img
                    className="contact-photo__preview"
                    src={photoToDataUrl(photo)}
                    alt={t('dialogs.contact.photoAltSet', {
                      name: form.displayName || t('dialogs.contact.photoNone'),
                    })}
                  />
                ) : (
                  <div
                    className="contact-photo__placeholder"
                    role="img"
                    aria-label={t('dialogs.contact.photoAltNone', {
                      name: form.displayName || '',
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
                      accept={ALLOWED_PHOTO_TYPES.join(',')}
                      className="sr-only"
                      onChange={(e) => void onPickPhoto(e)}
                    />
                    <button
                      type="button"
                      className="form__action"
                      onClick={() => photoInputRef.current?.click()}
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
              value={form.displayName}
              onChange={(e) =>
                setForm((p) => ({ ...p, displayName: e.target.value }))
              }
              autoComplete="off"
              spellCheck={false}
              required
              readOnly={viewOnly}
            />
            <span className="form__hint">
              {t('dialogs.contact.displayNameAutoHint')}
            </span>
          </label>

          <div className="form__row form__row--two">
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.contact.givenNameLabel')}
              </span>
              <input
                type="text"
                value={form.givenName}
                onChange={(e) => applyNamePart({ givenName: e.target.value })}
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
                value={form.familyName}
                onChange={(e) => applyNamePart({ familyName: e.target.value })}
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
                value={form.namePrefix}
                onChange={(e) => applyNamePart({ namePrefix: e.target.value })}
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
                value={form.nameSuffix}
                onChange={(e) => applyNamePart({ nameSuffix: e.target.value })}
                autoComplete="honorific-suffix"
                readOnly={viewOnly}
              />
            </label>
          </div>

          <label className="form__field">
            <span className="form__label">
              {t('dialogs.contact.organizationLabel')}
            </span>
            <input
              type="text"
              value={form.organization}
              onChange={(e) => applyNamePart({ organization: e.target.value })}
              autoComplete="organization"
              readOnly={viewOnly}
            />
          </label>

          {!form.isGroup && (
            <>
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.contact.jobTitleLabel')}
                </span>
                <input
                  type="text"
                  value={form.jobTitle}
                  onChange={(e) =>
                    setForm((p) => ({ ...p, jobTitle: e.target.value }))
                  }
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
                  onChange={(e) =>
                    setForm((p) => ({ ...p, department: e.target.value }))
                  }
                  autoComplete="off"
                  readOnly={viewOnly}
                />
              </label>
            </>
          )}

          <ChannelFieldset
            kind="email"
            values={form.emails}
            viewOnly={viewOnly}
            onChange={(next) => setForm((p) => ({ ...p, emails: next }))}
          />

          {!form.isGroup && (
            <>
              <ChannelFieldset
                kind="phone"
                values={form.phoneNumbers}
                viewOnly={viewOnly}
                onChange={(next) =>
                  setForm((p) => ({ ...p, phoneNumbers: next }))
                }
              />

              <ChannelFieldset
                kind="url"
                values={form.urls}
                viewOnly={viewOnly}
                onChange={(next) => setForm((p) => ({ ...p, urls: next }))}
              />
            </>
          )}

          <label className="form__field">
            <span className="form__label">
              {t('dialogs.contact.birthdayLabel')}
            </span>
            <input
              ref={birthdayRef}
              type="date"
              value={form.birthday}
              onChange={(e) =>
                setForm((p) => ({ ...p, birthday: e.target.value }))
              }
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

          {!form.isGroup && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.contact.anniversaryLabel')}
              </span>
              <input
                type="date"
                value={form.anniversary}
                onChange={(e) =>
                  setForm((p) => ({ ...p, anniversary: e.target.value }))
                }
                readOnly={viewOnly}
              />
              {!viewOnly && form.anniversary && (
                <button
                  type="button"
                  className="form__inline-clear"
                  onClick={() => setForm((p) => ({ ...p, anniversary: '' }))}
                >
                  {t('dialogs.contact.anniversaryClear')}
                </button>
              )}
            </label>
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
                onChange={(e) =>
                  setForm((p) => ({ ...p, notes: e.target.value }))
                }
                rows={3}
              />
            </label>
          )}

          {!form.isGroup && (
            <fieldset className="form__field">
              <legend className="form__label">
                {t('dialogs.contact.addressesLabel')}
              </legend>
              {form.addresses.length === 0 ? (
                <p className="form__hint">
                  {t('dialogs.contact.addressesEmpty')}
                </p>
              ) : (
                <ul className="form__address-list">
                  {form.addresses.map((addr, idx) => (
                    <AddressRow
                      key={idx}
                      index={idx}
                      address={addr}
                      viewOnly={viewOnly}
                      onChange={(next) => {
                        setForm((p) => ({
                          ...p,
                          addresses: p.addresses.map((a, i) =>
                            i === idx ? next : a,
                          ),
                        }));
                      }}
                      onRemove={() => {
                        setForm((p) => ({
                          ...p,
                          addresses: p.addresses.filter((_, i) => i !== idx),
                        }));
                      }}
                    />
                  ))}
                </ul>
              )}
              {!viewOnly && (
                <button
                  type="button"
                  className="form__action"
                  onClick={() => {
                    setForm((p) => ({
                      ...p,
                      addresses: [
                        ...p.addresses,
                        {
                          label: 'home',
                          street: '',
                          city: '',
                          region: '',
                          postal_code: '',
                          country: '',
                        },
                      ],
                    }));
                  }}
                >
                  {t('dialogs.contact.addressAdd')}
                </button>
              )}
            </fieldset>
          )}

          <label className="form__field form__field--check">
            <input
              type="checkbox"
              checked={form.isGroup}
              onChange={(e) =>
                setForm((p) => ({ ...p, isGroup: e.target.checked }))
              }
              disabled={viewOnly}
            />
            <span className="form__label">
              {t('dialogs.contact.isGroupLabel')}
            </span>
          </label>

          {form.isGroup &&
            (viewOnly ? (
              <ReadOnlyText
                label={t('dialogs.contact.membersLabel')}
                value={form.membersText}
              />
            ) : (
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.contact.membersLabel')}
                </span>
                <textarea
                  value={form.membersText}
                  onChange={(e) =>
                    setForm((p) => ({ ...p, membersText: e.target.value }))
                  }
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
              value={form.listId}
              onChange={(e) =>
                setForm((p) => ({ ...p, listId: e.target.value }))
              }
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
            <span id={titleId} className="sr-only" />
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
                onClick={() => {
                  if (!submitting) setConfirmDelete(true);
                }}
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

      <ConfirmDialog
        isOpen={confirmDelete}
        onClose={() => setConfirmDelete(false)}
        onConfirm={() => void performDelete()}
        title={t('dialogs.contact.deleteTitle')}
        message={t('dialogs.contact.deleteMessage', {
          name: contact?.display_name ?? '',
        })}
      />
      {moveAsk && (
        <ConfirmDialog
          isOpen
          onClose={() => setMoveAsk(null)}
          onConfirm={() => void save(true)}
          title={moveAsk.title}
          message={moveAsk.message}
          confirmLabel={moveAsk.confirm}
        />
      )}
    </>
  );
}

/** Repeating-row editor for one postal address.
 *  Lives as a sub-component so the parent dialog's render tree
 *  stays manageable and the address row can hold its own onChange
 *  fan-out without leaking field handlers up. */
/** The three labelled channel kinds, and the i18n keys + input semantics that
 *  differ between them. Everything else about a row is identical, so they
 *  share one component instead of three near-copies. */
const CHANNEL_KINDS = {
  email: {
    legend: 'dialogs.contact.emailsLabel',
    empty: 'dialogs.contact.emailsEmpty',
    add: 'dialogs.contact.emailAdd',
    value: 'dialogs.contact.emailValue',
    valueFor: 'dialogs.contact.emailValueFor',
    removed: 'dialogs.contact.emailRemoved',
    remove: 'dialogs.contact.emailRemove',
    removeAria: 'dialogs.contact.emailRemoveAria',
    inputMode: 'email',
    autoComplete: 'off',
    defaultLabel: 'home',
  },
  phone: {
    legend: 'dialogs.contact.phoneNumbersLabel',
    empty: 'dialogs.contact.phonesEmpty',
    add: 'dialogs.contact.phoneAdd',
    value: 'dialogs.contact.phoneValue',
    valueFor: 'dialogs.contact.phoneValueFor',
    removed: 'dialogs.contact.phoneRemoved',
    remove: 'dialogs.contact.phoneRemove',
    removeAria: 'dialogs.contact.phoneRemoveAria',
    inputMode: 'tel',
    autoComplete: 'off',
    defaultLabel: 'mobile',
  },
  url: {
    legend: 'dialogs.contact.urlsLabel',
    empty: 'dialogs.contact.urlsEmpty',
    add: 'dialogs.contact.urlAdd',
    value: 'dialogs.contact.urlValue',
    valueFor: 'dialogs.contact.urlValueFor',
    removed: 'dialogs.contact.urlRemoved',
    remove: 'dialogs.contact.urlRemove',
    removeAria: 'dialogs.contact.urlRemoveAria',
    inputMode: 'url',
    autoComplete: 'off',
    defaultLabel: 'home',
  },
} as const;

type ChannelKind = keyof typeof CHANNEL_KINDS;

/** i18n key for one of the offered labels. */
function labelKey(label: ContactLabel): string {
  return `dialogs.contact.channelLabel.${label}`;
}

/** One list of labelled values — emails, phones or websites — with an Add
 *  button below. Mirrors the postal-address fieldset right beside it so the
 *  dialog has one repeating-row idiom rather than two. */
function ChannelFieldset({
  kind,
  values,
  viewOnly,
  onChange,
}: {
  kind: ChannelKind;
  values: ContactValue[];
  viewOnly: boolean;
  onChange: (next: ContactValue[]) => void;
}) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const spec = CHANNEL_KINDS[kind];
  const addRef = useRef<HTMLButtonElement | null>(null);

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
    onChange(values.filter((_, i) => i !== idx));
    announce(t(spec.removed, { index: idx + 1 }));
    requestAnimationFrame(() => addRef.current?.focus({ preventScroll: true }));
  };

  return (
    <fieldset className="form__field">
      <legend className="form__label">{t(spec.legend)}</legend>
      {values.length === 0 ? (
        <p className="form__hint">{t(spec.empty)}</p>
      ) : (
        <ul className="form__address-list">
          {values.map((entry, idx) => (
            <ChannelRow
              key={idx}
              kind={kind}
              index={idx}
              entry={entry}
              viewOnly={viewOnly}
              onChange={(next) =>
                onChange(values.map((v, i) => (i === idx ? next : v)))
              }
              onRemove={() => removeAt(idx)}
            />
          ))}
        </ul>
      )}
      {!viewOnly && (
        <button
          ref={addRef}
          type="button"
          className="form__action"
          onClick={() =>
            onChange([...values, { value: '', label: spec.defaultLabel }])
          }
        >
          {t(spec.add)}
        </button>
      )}
    </fieldset>
  );
}

/** A single labelled value: the label picker, the free-text label field when
 *  the picker is on "custom", the value, and Remove.
 *
 *  The custom option is not decoration — CardDAV and Google both store the
 *  user's own word, and a contact that arrives with "Ferienhaus" on a number
 *  must be editable without that word silently becoming "other" on save. */
function ChannelRow({
  kind,
  index,
  entry,
  viewOnly,
  onChange,
  onRemove,
}: {
  kind: ChannelKind;
  index: number;
  entry: ContactValue;
  viewOnly: boolean;
  onChange: (next: ContactValue) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const spec = CHANNEL_KINDS[kind];
  const known = knownLabel(entry.label);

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
   *
   * The mobile picker never had either bug because it gates on its own draft
   * choice; this is the same arrangement.
   */
  const [customMode, setCustomMode] = useState(
    entry.label !== null && known === null,
  );
  const isCustom = customMode;
  return (
    <li className="form__address-row">
      <div className="form__address-row-header">
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.channelLabelFor', { index: index + 1 })}
          </span>
          <select
            value={isCustom ? '__custom__' : (known ?? '__none__')}
            onChange={(e) => {
              const next = e.target.value;
              setCustomMode(next === '__custom__');
              if (next === '__none__') {
                onChange({ ...entry, label: null });
              } else if (next === '__custom__') {
                // Start from the word already on the row when it is the user's
                // own; a known label is a slot name, not something to seed a
                // free-text field with.
                onChange({ ...entry, label: known ? '' : (entry.label ?? '') });
              } else {
                onChange({ ...entry, label: next });
              }
            }}
            disabled={viewOnly}
          >
            <option value="__none__">
              {t('dialogs.contact.channelLabelNone')}
            </option>
            {CONTACT_LABELS.map((label) => (
              <option key={label} value={label}>
                {t(labelKey(label))}
              </option>
            ))}
            <option value="__custom__">
              {t('dialogs.contact.channelLabelCustom')}
            </option>
          </select>
        </label>
        {!viewOnly && (
          <button
            type="button"
            className="form__action"
            onClick={onRemove}
            aria-label={t(spec.removeAria, { index: index + 1 })}
          >
            {t(spec.remove)}
          </button>
        )}
      </div>
      {isCustom && (
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.channelLabelCustomValue')}
          </span>
          <input
            type="text"
            value={entry.label ?? ''}
            onChange={(e) => onChange({ ...entry, label: e.target.value })}
            readOnly={viewOnly}
            autoComplete="off"
          />
        </label>
      )}
      <label className="form__field">
        {/* The row number belongs in the name: three phone fields all called
            "Phone number" leave a screen-reader user with no way to tell
            which one they have tabbed back into. Same shape the mobile
            editor uses. */}
        <span className="form__label">
          {t(spec.valueFor, { index: index + 1 })}
        </span>
        <input
          // Deliberately `text` with an inputMode hint rather than
          // type="url"/"email". Those types make the browser refuse to submit
          // the whole form for a website typed without a scheme — with no
          // error the dialog controls, so a screen-reader user hears Save do
          // nothing and cannot find out why. The mobile editor accepts the
          // same input, and the two must agree on what is savable.
          type="text"
          inputMode={spec.inputMode}
          value={entry.value}
          onChange={(e) => onChange({ ...entry, value: e.target.value })}
          readOnly={viewOnly}
          autoComplete={spec.autoComplete}
          spellCheck={false}
        />
      </label>
    </li>
  );
}

function AddressRow({
  index,
  address,
  viewOnly,
  onChange,
  onRemove,
}: {
  index: number;
  address: ContactAddress;
  viewOnly: boolean;
  onChange: (next: ContactAddress) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  // The label dropdown offers the three canonical slots the
  // adapters round-trip natively (Google / Graph use `home` /
  // `work` / `other` directly; vCard ADR uses them via the TYPE
  // parameter; EWS uses Home / Business / Other Keys). A custom
  // label still round-trips on read but the editor stays simple.
  const labelOptions: { value: string; key: string }[] = [
    { value: 'home', key: 'dialogs.contact.addressLabelHome' },
    { value: 'work', key: 'dialogs.contact.addressLabelWork' },
    { value: 'other', key: 'dialogs.contact.addressLabelOther' },
  ];
  // Named for what it is rather than `knownLabel` — that name now belongs to
  // the shared channel helper imported at the top of the file.
  const labelIsOffered = labelOptions.some((o) => o.value === address.label);
  const update = <K extends keyof ContactAddress>(
    key: K,
    value: ContactAddress[K],
  ) => onChange({ ...address, [key]: value });
  return (
    <li className="form__address-row">
      <div className="form__address-row-header">
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.addressLabel', { index: index + 1 })}
          </span>
          <select
            value={labelIsOffered ? (address.label ?? '') : '__custom__'}
            onChange={(e) => {
              const next = e.target.value;
              if (next === '__custom__') return;
              update('label', next);
            }}
            disabled={viewOnly}
          >
            {labelOptions.map((o) => (
              <option key={o.value} value={o.value}>
                {t(o.key)}
              </option>
            ))}
            {!labelIsOffered && address.label && (
              <option value="__custom__">{address.label}</option>
            )}
          </select>
        </label>
        {!viewOnly && (
          <button
            type="button"
            className="form__action"
            onClick={onRemove}
            aria-label={t('dialogs.contact.addressRemoveAria', {
              index: index + 1,
            })}
          >
            {t('dialogs.contact.addressRemove')}
          </button>
        )}
      </div>
      {viewOnly ? (
        <ReadOnlyText label={t('dialogs.contact.addressStreet')} value={address.street ?? ''} />
      ) : (
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.contact.addressStreet')}
          </span>
          <textarea
            value={address.street ?? ''}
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
            value={address.postal_code ?? ''}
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
            value={address.city ?? ''}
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
            value={address.region ?? ''}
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
            value={address.country ?? ''}
            onChange={(e) => update('country', e.target.value)}
            readOnly={viewOnly}
            autoComplete="country-name"
          />
        </label>
      </div>
    </li>
  );
}
