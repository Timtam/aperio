// What you do with contacts. The core asks what there is to ask, writes, and says what
// became of it (`host_core::contact_actions`); a frontend shows its questions and tells you.

import { acting, type Became } from './acting';
import type { ContactDone } from './generated/ContactDone';
import type { ContactToSave } from './generated/ContactToSave';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import type { Asker } from './steps';
import type { Contact } from './types';

export type { ContactDone, ContactToSave };

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type ContactTold = Became<ContactDone>;

/** Each of them says what became of it and never rejects; `null` where a question was left
 *  without an answer, so nothing happened. */
export interface ContactActions {
  /** What an editor has: a change of its contact, or a new one. */
  save(save: ContactToSave, asker: Asker): Promise<ContactTold | null>;
  remove(contact: Contact, asker: Asker): Promise<ContactTold | null>;
}

/** What you do with contacts, said in `language`. */
export function contactActions(t: Translate, language: string): ContactActions {
  const { asked } = acting(t, language);
  return {
    save: async (save, asker) => {
      const told = await asked(
        (said) => hostCall('save_contact', { save, said, lang: language }),
        asker,
      );
      const isMade = save.contact === null && told !== null && told.stands !== 'nothing';
      if (isMade) noteUsed('contacts', save.form.list_id);
      return told;
    },
    remove: (contact, asker) =>
      asked((said) => hostCall('delete_contact', { contact, said }), asker),
  };
}
