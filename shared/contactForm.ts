// A contact while it is written in an editor (`cal_core::contact_form`). A plain field an
// editor sets itself; what takes others along it asks for here.

import { coreRule } from './core';
import { say } from './say';
import type { Contact, ContactForm, ContactFormChange } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export const contactFormOf = (contact: Contact): ContactForm =>
  coreRule('contact_form', { opens: 'contact', contact });

/** A new one, in `list_id` or nowhere yet (`''`). */
export const newContactForm = (list_id: string): ContactForm =>
  coreRule('contact_form', { opens: 'new', list_id });

export const contactFormWith = (form: ContactForm, change: ContactFormChange): ContactForm =>
  coreRule('contact_form_with', form, change);

/** Whether something would be lost with it, which `opened` was. */
export const contactFormChanged = (form: ContactForm, opened: ContactForm): boolean =>
  coreRule('contact_form_changed', form, opened);

/** Why a picture of `bytes` cannot be a contact's; `null` where it can. */
export function contactPhotoRefused(
  contentType: string,
  bytes: number,
  t: Translate,
): string | null {
  const why = coreRule('contact_photo_refused', contentType, bytes);
  return why && say(why, t);
}
