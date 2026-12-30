// A task or event whose change has not arrived says so wherever it is listed: in words at the
// end of its name, and with a mark for the eye that no screen reader hears.

import { shippedIn } from './sources';

const NAMES =
  /prioritySuffix\(|effortSuffix\(|dialogs\.search\.(task|event)Aria|views\.contacts\.searchEmpty|views\.eventCancelledSuffix/;

/** The sources under `folder` that name a task or event or list the contacts, and those of
 *  them that do not say it. */
export function namingIn(folder: string): { naming: string[]; silent: string[] } {
  const naming = shippedIn(folder).filter(({ file, text }) => file.endsWith('.tsx') && NAMES.test(text));
  const silent = naming.filter(({ text }) => {
    // `rowSaid` says it for the rows of the day-start review.
    const says = /pendingSuffix\(|rowSaid\(/.test(text);
    return !says || !text.includes('<PendingGlyph ');
  });
  return { naming: naming.map(({ file }) => file), silent: silent.map(({ file }) => file) };
}
