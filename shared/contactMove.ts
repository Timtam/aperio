/**
 * What is said of a contact that is moved to another address book: what that one has no
 * place for, before, and what became of the original, after.
 */

import type { Contact } from './generated/Contact';
import type { ContactLoss } from './generated/ContactLoss';
import type { ContactPart } from './generated/ContactPart';
import { originalKeptSentence } from './movedOriginals';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The words the editor has for each part. */
const PART_KEYS: Record<Exclude<ContactPart, 'photo'>, string> = {
  'display-name': 'dialogs.contact.displayNameLabel',
  'name-prefix': 'dialogs.contact.namePrefixLabel',
  'name-suffix': 'dialogs.contact.nameSuffixLabel',
  organization: 'dialogs.contact.organizationLabel',
  emails: 'dialogs.contact.emailsLabel',
  'phone-numbers': 'dialogs.contact.phoneNumbersLabel',
  urls: 'dialogs.contact.urlsLabel',
  addresses: 'dialogs.contact.addressesLabel',
  anniversary: 'dialogs.contact.anniversaryLabel',
  notes: 'dialogs.contact.notesLabel',
  members: 'dialogs.contact.membersLabel',
};

/** What is asked before a contact goes to a book that cannot keep all of it. */
export interface ContactLossQuestion {
  title: string;
  message: string;
  confirm: string;
}

/** The question before the contact `name` goes to `book`, which has no place for `losses`;
 *  `null` where nothing is lost. `day` says a `YYYY-MM-DD` in full. */
export function contactLossQuestion(
  { name, book, losses }: { name: string; book: string; losses: readonly ContactLoss[] },
  t: Translate,
  day: (key: string) => string,
): ContactLossQuestion | null {
  if (losses.length === 0) return null;
  const valueOf = (part: ContactPart, value: string) =>
    part === 'anniversary' ? day(value) : value;
  const lost = losses.map(({ part, values }) =>
    part === 'photo'
      ? t('dialogs.contact.move.lostPhoto')
      : t('dialogs.contact.move.lost', {
          part: t(PART_KEYS[part]),
          values: values.map((value) => valueOf(part, value)).join('; '),
        }),
  );
  const intro = t('dialogs.contact.move.message', { name, book });
  return {
    title: t('dialogs.contact.move.title'),
    message: [intro, ...lost, t('dialogs.contact.move.question')].join(' '),
    confirm: t('dialogs.contact.move.confirm'),
  };
}

/** What is said of the original of `moved`, which is still in its old book; `null` where it
 *  is gone, or nothing was moved. */
export function contactOriginalSentence(
  moved: Pick<Contact, 'display_name' | 'members' | 'original_left_in'>,
  bookName: (id: string) => string | undefined,
  t: Translate,
): string | null {
  const left = moved.original_left_in;
  if (left == null) return null;
  const title = moved.display_name;
  if (left.deletion !== 'kept') {
    return originalKeptSentence([{ title, original_left_in: left }], bookName, t);
  }
  // Only the original has the picture, or all of its members.
  const source = bookName(left.container) ?? left.container;
  const kept = moved.members == null ? 'keptForPhoto' : 'keptForMembers';
  return t(`dialogs.contact.move.${kept}`, { title, source });
}
