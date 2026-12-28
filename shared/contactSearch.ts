/**
 * A contact search that is still open is asked again with every address book that comes in:
 * the search itself had it read in the background. What both apps need for that.
 */

import type { Contact } from './generated/Contact';
import { lastingKey } from './ownNames';

type Row = Pick<Contact, 'id' | 'list_id' | 'was'>;

/**
 * What the core calls the native id. What stands behind `|` tells no contacts apart:
 * Exchange's version, which changes with the contact, or CardDAV's UID.
 */
const nativeId = (id: string): string => id.split('|', 1)[0];

/**
 * Whether two rows are the same contact, also where it was changed in between, or got its
 * provider's name.
 */
export function sameContact(a: Row, b: Row): boolean {
  if (a.list_id !== b.list_id) return false;
  return nativeId(a.id) === nativeId(b.id) || lastingKey(a) === lastingKey(b);
}

/**
 * Which answers to a question count. An answer that comes after the question was asked again
 * still does: the next one may take as long, and nothing would show until the last asking.
 * One to another question does not, nor one older than what is shown already.
 */
export class OpenQuestion {
  private question: string | null = null;
  private asked = 0;
  private shown = 0;

  /** What the question is from now on, `null` for none. */
  about(question: string | null): void {
    if (question === this.question) return;
    this.question = question;
    this.shown = this.asked;
  }

  /** Ask it; the answer calls the returned function to hear whether it counts. */
  ask(): () => boolean {
    const question = this.question;
    const turn = (this.asked += 1);
    return () => {
      if (question !== this.question || turn <= this.shown) return false;
      this.shown = turn;
      return true;
    };
  }
}
