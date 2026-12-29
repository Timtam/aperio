// Mobile contacts api-client: what the contact screens ask of the host
// (`hostCall`), over the local address book and the accounts'.

import {
  hostCall,
  type Contact,
  type ContactListRow,
  type ContactPhoto,
  type ContactsSyncStatus,
  type ShownBook,
  visibilityStored,
} from '@aperio/shared';

import i18n from '../../i18n';

export type {
  Contact,
  ContactListRow as ContactList,
  ContactPhoto,
  ContactsSyncStatus,
  ShownBook,
} from '@aperio/shared';

// ── Address books ────────────────────────────────────────────────────────────

/** All address books (local + external); also primes the Host's route map, so
 *  call it before contact operations. */
export const listContactLists = async (): Promise<ContactListRow[]> =>
  hostCall('list_contact_lists', { lang: i18n.language });

// ── Contacts ─────────────────────────────────────────────────────────────────

/** The contacts by address book, of the books this device shows. */
export const contactBooks = async (): Promise<ShownBook[]> => {
  await visibilityStored();
  return hostCall('contact_books', { language: i18n.language });
};

/** Those of them that match, asked of every account that has some. */
export const foundContacts = async (query: string): Promise<ShownBook[]> => {
  await visibilityStored();
  return hostCall('found_contacts', { query, language: i18n.language });
};

export const getContacts = async (listId: string): Promise<Contact[]> =>
  hostCall('get_contacts', { list_id: listId });

/** Cross-account contact search (local FTS + each external provider's search,
 *  incl. directories like the GAL). Local hits first. Read-only — no push. */
export const searchContacts = async (query: string): Promise<Contact[]> =>
  hostCall('search_contacts', { query });

// ── Contact photos ───────────────────────────────────────────────────────────

/** The contact's avatar, or `null` when it has none. Call only when the
 *  contact's `has_photo` is true (a no-photo contact returns `null`, not an
 *  error). Routed by the owning `listId`. */
export const getContactPhoto = async (
  id: string,
  listId: string | null = null,
): Promise<ContactPhoto | null> =>
  hostCall('get_contact_photo', { id, list_id: listId });

// ── Contact sync (§10.5) ──────────────────────────────────────────────────────
//
// The contact sync is the refresh of external data (host-core, shared with the
// desktop): every warm pass reads the external books with the calendars and
// task lists, on the one refresh interval (Allgemein, `sync.intervalMinutes`).
// "Sync now" is a contacts-only pass. At the end of every pass the host tells
// `contacts_synced`; the screen seeds its footer from `getContactsSyncStatus`
// and reconciles then. The include-read-only pref is device-local.

/** "Sync now": a contacts-only pass (warms every external book's cache).
 *  `includeReadOnly`: `null` reads the persisted pref (matches the desktop
 *  manual button); `true`/`false` overrides it. Resolves `false` when the pass
 *  waits behind a running one; the host tells `contacts_synced` either way. */
export const syncContactsNow = (
  includeReadOnly: boolean | null = null,
): Promise<boolean> => hostCall('sync_contacts_now', { include_read_only: includeReadOnly });

/** The current contact-sync status. */
export const getContactsSyncStatus = async (): Promise<ContactsSyncStatus> =>
  hostCall('get_contacts_sync_status');

/** Persist the "also pull read-only directories" toggle. Device-local. */
export const setContactsIncludeReadOnlyOnSync = (
  enabled: boolean,
): Promise<void> => hostCall('set_contacts_include_read_only_on_sync', { enabled });

/** Delete what this device stores of the external address books, but for a
 *  contact with a change that has not arrived, and reset "last synced" to never.
 *  Resolves to the number of accounts contacts were deleted of. */
export const clearContactsCache = (): Promise<number> =>
  hostCall('clear_contacts_cache');
