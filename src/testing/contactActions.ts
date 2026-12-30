// What the core answers to something done with a contact, for tests of the surfaces that ask
// for it. What it asks, writes and says is tested in `host_core::contact_actions`.

import type { ContactDone, Step } from '@aperio/shared';

import { words } from './removals';

/** It is done, said with `text`. */
export const contactDone = (
  text: string,
  more: Partial<ContactDone> = {},
): Step<ContactDone> => ({
  step: 'done',
  said: words(text),
  stands: 'whole',
  contact: null,
  ...more,
});
