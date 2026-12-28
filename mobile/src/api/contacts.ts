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
import {
  hostCall,
  type Contact,
  type ContactListRow,
  type ContactLoss,
  type ContactPhoto,
  type ContactsSyncStatus,
  type NewContact,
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

export type {
  Contact,
  ContactAddress,
  ContactListRow as ContactList,
  ContactPhoto,
  ContactsSyncStatus,
  NewContact,
} from '@aperio/shared';

// ── Address books ────────────────────────────────────────────────────────────

/** All address books (local + external); also primes the Host's route map, so
 *  call it before contact operations. */
export const listContactLists = async (): Promise<ContactListRow[]> =>
  hostCall('list_contact_lists');

export const createContactList = async (name: string): Promise<ContactListRow> =>
  hostCall('create_contact_list', { name });

export const deleteContactList = (id: string): Promise<void> =>
  replanningBirthdays(hostCall('delete_contact_list', { id }));

// ── Contacts ─────────────────────────────────────────────────────────────────

export const getContacts = async (listId: string): Promise<Contact[]> =>
  hostCall('get_contacts', { list_id: listId });

/** Cross-account contact search (local FTS + each external provider's search,
 *  incl. directories like the GAL). Local hits first. Read-only — no push. */
export const searchContacts = async (query: string): Promise<Contact[]> =>
  hostCall('search_contacts', { query });

export const createContact = async (
  listId: string,
  contact: NewContact,
): Promise<Contact> =>
  replanningBirthdays(hostCall('create_contact', { list_id: listId, contact }));

/** What would be lost of `contact`, saved over `before`, by moving it to its book. */
export const contactLosses = async (
  contact: Contact,
  before: Contact,
): Promise<ContactLoss[]> =>
  hostCall('contact_losses', { contact, before });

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
  replanningBirthdays(hostCall('update_contact', { contact, before }));

/** Delete a contact. Pass the owning `listId` so the delete routes to the right
 *  account (external contacts need it; local ones ignore it). The contact as it is
 *  shown until then where the deletion waits; `null` where it is gone. */
export const deleteContact = async (
  id: string,
  listId: string | null = null,
): Promise<Contact | null> => {
  return replanningBirthdays(hostCall('delete_contact', { id, list_id: listId }));
};

// ── Contact photos ───────────────────────────────────────────────────────────

/** The contact's avatar, or `null` when it has none. Call only when the
 *  contact's `has_photo` is true (a no-photo contact returns `null`, not an
 *  error). Routed by the owning `listId`. */
export const getContactPhoto = async (
  id: string,
  listId: string | null = null,
): Promise<ContactPhoto | null> =>
  hostCall('get_contact_photo', { id, list_id: listId });

/** Set (or replace) a contact's avatar. `data` is base64 image bytes. Routed by
 *  `listId`. Rejects (Unsupported) on a provider that doesn't model photos. */
export const setContactPhoto = (
  id: string,
  photo: ContactPhoto,
  listId: string | null = null,
): Promise<void> =>
  hostCall('set_contact_photo', { id, list_id: listId, photo });

/** Remove a contact's avatar (other fields untouched). Routed by `listId`. */
export const deleteContactPhoto = (
  id: string,
  listId: string | null = null,
): Promise<void> => hostCall('delete_contact_photo', { id, list_id: listId });

// ── Contact sync (§10.5) ──────────────────────────────────────────────────────
//
// The contact sync is the refresh of external data (host-core, shared with the
// desktop): every warm pass reads the external books with the calendars and
// task lists, on the one refresh interval (Allgemein, `sync.intervalMinutes`).
// "Sync now" is a contacts-only pass. Every pass ends with the native
// `onContactsSynced` event; the screen seeds its footer from
// `getContactsSyncStatus` and reconciles on that event. The include-read-only
// pref is device-local.

/** "Sync now": a contacts-only pass (warms every external book's cache).
 *  `includeReadOnly`: `null` reads the persisted pref (matches the desktop
 *  manual button); `true`/`false` overrides it. Resolves `false` when the pass
 *  waits behind a running one; `onContactsSynced` follows either way. */
export const syncContactsNow = (
  includeReadOnly: boolean | null = null,
): Promise<boolean> => hostCall('sync_contacts_now', { include_read_only: includeReadOnly });

/** The current contact-sync status. */
export const getContactsSyncStatus = async (): Promise<ContactsSyncStatus> =>
  hostCall('get_contacts_sync_status');

/** Listen for the end of every pass that read the contacts (each refresh of
 *  external data, and "Sync now"). Returns the unsubscribe. */
export function onContactsSynced(listener: () => void): () => void {
  const sub = CalFfi.addListener('onContactsSynced', () => listener());
  return () => sub.remove();
}

/** Persist the "also pull read-only directories" toggle. Device-local. */
export const setContactsIncludeReadOnlyOnSync = (
  enabled: boolean,
): Promise<void> => hostCall('set_contacts_include_read_only_on_sync', { enabled });

/** Delete what this device stores of the external address books, but for a
 *  contact with a change that has not arrived, and reset "last synced" to never.
 *  Resolves to the number of accounts contacts were deleted of. */
export const clearContactsCache = (): Promise<number> =>
  hostCall('clear_contacts_cache');
