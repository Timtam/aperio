import type { Contact, ShownBook } from '@aperio/shared';

/** An address book with `contacts`, as the host lists it. */
export const aBook = (contacts: Contact[], over: Partial<ShownBook> = {}): ShownBook => ({
  id: 'book-1',
  heading: [{ words: 'Freunde' }],
  name: 'Freunde',
  account_id: 'local',
  read_only: false,
  contacts,
  ...over,
});
