import { primaryChannelValue } from './contactChannels';
import type { Contact } from './types';

/** Display format for an attendee picked from a contact:
 *  `"Display Name <email>"` when an email is available, display name alone
 *  when not (the chip shows the contact name either way; the email is what
 *  the calendar sync layer later reaches for).
 *
 *  The desktop's AttendeePicker and the phone's AttendeesEditor both show it. */
export function formatAttendee(contact: Pick<Contact, 'display_name' | 'emails'>): string {
  const email = primaryChannelValue(contact.emails);
  if (email) {
    return `${contact.display_name} <${email}>`;
  }
  return contact.display_name;
}
