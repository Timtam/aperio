// Mobile contacts api-client — the engine-reuse boundary for the contacts
// surface (the Host: local address book + statically-embedded external
// CardDAV/Google/EWS providers). JSON passthrough over the Host's contact
// methods; the wire shapes are the cal_core/desktop serde shape.
//
// Contacts are NOT on the sync event log (local contacts are device-local;
// external ones self-sync via their provider), so — unlike tasks/events — the
// mutations here do NOT kick a background sync push. They do re-plan the
// reminders: a birthday that came, changed or went is a birthday reminder that
// did (`refreshRemindersSoon`, debounced). The composite types are
// defined here for now (like Calendar in ./calendar), reusing leaf types from
// @aperio/shared; they hoist to @aperio/shared in a later consolidation.

import CalFfi from '../../modules/cal-ffi';
import type {
  Contact,
  ContactAddress,
  ContactLoss,
  ContainerColor,
  GroupMember,
  WireContactValue,
} from '@aperio/shared';

import { refreshRemindersSoon } from '../reminders/scheduler';

/** Run a contact write, then re-plan the reminders — after a failure too, as a
 *  write whose answer was lost may have landed. */
async function replanningBirthdays<T>(write: Promise<T>): Promise<T> {
  try {
    return await write;
  } finally {
    refreshRemindersSoon();
  }
}

/** An address book enriched with its owning account (the `ContactListRow`
 *  wire shape). `account_id === 'local'` marks the device-local book. */
export interface ContactList {
  id: string;
  name: string;
  color: ContainerColor | null;
  color_label: string | null;
  read_only: boolean;
  account_id: string;
}

export type { Contact, ContactAddress } from '@aperio/shared';

/** A new (unsaved) contact — the cal_core `NewContact` wire shape. */
export interface NewContact {
  display_name: string;
  given_name: string | null;
  family_name: string | null;
  /** Honorific name prefix ("Prof. Dr.") and suffix ("jun.") — vCard `N`
   *  components 4/5, Google honorificPrefix/Suffix, Graph title/generation.
   *  EWS surfaces neither (read-only CompleteName), so they stay null there. */
  name_prefix: string | null;
  name_suffix: string | null;
  organization: string | null;
  /** See `Contact.emails`. Write with `fromContactValues`. */
  emails: WireContactValue[];
  phone_numbers: WireContactValue[];
  urls: WireContactValue[];
  birthday: string | null;
  anniversary: string | null;
  job_title: string | null;
  department: string | null;
  notes: string | null;
  addresses: ContactAddress[];
  members: GroupMember[] | null;
  /** Optional avatar to attach on create (`{content_type, data:<base64>}`). */
  photo: ContactPhoto | null;
}

// ── Address books ────────────────────────────────────────────────────────────

/** All address books (local + external); also primes the Host's route map, so
 *  call it before contact operations. */
export const listContactLists = async (): Promise<ContactList[]> =>
  JSON.parse(await CalFfi.contactListsJson()) as ContactList[];

export const createContactList = async (name: string): Promise<ContactList> =>
  JSON.parse(await CalFfi.createContactListJson(name)) as ContactList;

export const deleteContactList = (id: string): Promise<void> =>
  replanningBirthdays(CalFfi.deleteContactList(id));

// ── Contacts ─────────────────────────────────────────────────────────────────

export const getContacts = async (listId: string): Promise<Contact[]> =>
  JSON.parse(await CalFfi.contactsJson(listId)) as Contact[];

/** Cross-account contact search (local FTS + each external provider's search,
 *  incl. directories like the GAL). Local hits first. Read-only — no push. */
export const searchContacts = async (query: string): Promise<Contact[]> =>
  JSON.parse(await CalFfi.searchContactsJson(query)) as Contact[];

export const createContact = async (
  listId: string,
  contact: NewContact,
): Promise<Contact> =>
  JSON.parse(
    await replanningBirthdays(CalFfi.createContactJson(listId, JSON.stringify(contact))),
  ) as Contact;

/** What would be lost of `contact`, saved over `before`, by moving it to its book. */
export const contactLosses = async (
  contact: Contact,
  before: Contact,
): Promise<ContactLoss[]> =>
  JSON.parse(
    await CalFfi.contactLossesJson(JSON.stringify(contact), JSON.stringify(before)),
  ) as ContactLoss[];

/** Save an edited contact; its `list_id` selects the route. In another book than
 *  `before` it is moved there, with its photo. `before` is the
 *  contact as the editor opened it: where somebody else changed it since, the
 *  edit goes over what stands there now, unless both changed the same thing. The
 *  contact as it is shown from here on: where its provider cannot take the edit
 *  now, it waits, and `pending` says so. */
export const updateContact = async (
  contact: Contact,
  before: Contact,
): Promise<Contact> =>
  JSON.parse(
    await replanningBirthdays(
      CalFfi.updateContactJson(JSON.stringify({ ...contact, before })),
    ),
  ) as Contact;

/** Delete a contact. Pass the owning `listId` so the delete routes to the right
 *  account (external contacts need it; local ones ignore it). The contact as it is
 *  shown until then where the deletion waits; `null` where it is gone. */
export const deleteContact = async (
  id: string,
  listId: string | null = null,
): Promise<Contact | null> => {
  const shown = await replanningBirthdays(CalFfi.deleteContactJson(id, listId));
  return shown == null ? null : (JSON.parse(shown) as Contact);
};

// ── Contact photos ───────────────────────────────────────────────────────────

/** A contact avatar — its MIME type + the raw bytes as base64 (the cal_core
 *  `ContactPhoto` wire shape; `data` is base64-encoded on both directions). */
export interface ContactPhoto {
  content_type: string;
  /** Base64-encoded image bytes. */
  data: string;
}

/** The contact's avatar, or `null` when it has none. Call only when the
 *  contact's `has_photo` is true (a no-photo contact returns `null`, not an
 *  error). Routed by the owning `listId`. */
export const getContactPhoto = async (
  id: string,
  listId: string | null = null,
): Promise<ContactPhoto | null> =>
  JSON.parse(await CalFfi.getContactPhotoJson(id, listId)) as ContactPhoto | null;

/** Set (or replace) a contact's avatar. `data` is base64 image bytes. Routed by
 *  `listId`. Rejects (Unsupported) on a provider that doesn't model photos. */
export const setContactPhoto = (
  id: string,
  photo: ContactPhoto,
  listId: string | null = null,
): Promise<void> =>
  CalFfi.setContactPhotoJson(id, listId, JSON.stringify(photo));

/** Remove a contact's avatar (other fields untouched). Routed by `listId`. */
export const deleteContactPhoto = (
  id: string,
  listId: string | null = null,
): Promise<void> => CalFfi.deleteContactPhoto(id, listId);

// ── Contact sync (§10.5) ──────────────────────────────────────────────────────
//
// The contact sync is the refresh of external data (host-core, shared with the
// desktop): every warm pass reads the external books with the calendars and
// task lists, on the one refresh interval (Allgemein, `sync.intervalMinutes`).
// "Sync now" is a contacts-only pass. Every pass ends with the native
// `onContactsSynced` event; the screen seeds its footer from
// `getContactsSyncStatus` and reconciles on that event. The include-read-only
// pref is device-local.

/** Contact-sync status (the `ContactsSyncStatus` wire shape) — the Settings
 *  footer + the seed for the include-read-only toggle. */
export interface ContactsSyncStatus {
  /** RFC-3339 of the last successful pass, or null when never synced. */
  last_synced_at: string | null;
  in_flight: boolean;
  include_read_only_on_sync: boolean;
}

/** Payload of the `onContactsSynced` event (the `ContactsSyncedPayload` shape). */
export interface ContactsSyncedPayload {
  last_synced_at: string;
  succeeded_accounts: string[];
  failed_accounts: string[];
  /** Another pass, which reads the contacts too, starts at once. */
  in_flight: boolean;
}

/** "Sync now": a contacts-only pass (warms every external book's cache).
 *  `includeReadOnly`: `null` reads the persisted pref (matches the desktop
 *  manual button); `true`/`false` overrides it. Resolves `false` when the pass
 *  waits behind a running one; `onContactsSynced` follows either way. */
export const syncContactsNow = (
  includeReadOnly: boolean | null = null,
): Promise<boolean> => CalFfi.syncContactsNow(includeReadOnly);

/** The current contact-sync status. */
export const getContactsSyncStatus = async (): Promise<ContactsSyncStatus> =>
  JSON.parse(await CalFfi.getContactsSyncStatusJson()) as ContactsSyncStatus;

/** Listen for the end of every pass that read the contacts (each refresh of
 *  external data, and "Sync now"). Returns the unsubscribe. */
export function onContactsSynced(listener: () => void): () => void {
  const sub = CalFfi.addListener('onContactsSynced', () => listener());
  return () => sub.remove();
}

/** Persist the "also pull read-only directories" toggle. Device-local. */
export const setContactsIncludeReadOnlyOnSync = (
  enabled: boolean,
): Promise<void> => CalFfi.setContactsIncludeReadOnlyOnSync(enabled);

/** Drop every external book's contact cache + reset "last synced" to never.
 *  Resolves to the number of accounts the invalidate succeeded against. */
export const clearContactsCache = (): Promise<number> =>
  CalFfi.clearContactsCache();
