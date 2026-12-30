// What the core says to the reader, in this frontend's language.

import type { Message } from './generated/Message';
import type { Sentence } from './generated/Sentence';
import type { Slot } from './generated/Slot';
import {
  formatClock,
  formatDayAndTime,
  formatDayMonth,
  formatLongDay,
  formatNamedDay,
  formatTimeOfDay,
} from './intlNames';
import { joinNames } from './listWords';
import { localDateKey } from './dateKey';

export type { Message, Sentence };

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * `message` (`cal_core::message`) in words: its keys looked up with `t`, a
 * space between its sentences, and a full stop where one ends without a mark
 * and another follows. One that ends on "the 15th." has only that one; what fills
 * a slot keeps the stops it has.
 * `language` writes out the days and times it names.
 */
export function say(message: Message, t: Translate, language = 'en'): string {
  const inWords = (slot: Slot): string | number => {
    if (Array.isArray(slot)) return say(slot, t, language);
    if (typeof slot !== 'object') return slot;
    if ('first' in slot) {
      const first = say(slot.first, t, language);
      return first.charAt(0).toLocaleUpperCase(language) + first.slice(1);
    }
    if ('day' in slot) return formatDayMonth(slot.day, language);
    if ('date' in slot) return formatLongDay(slot.date, language);
    if ('named' in slot) return formatNamedDay(slot.named, language);
    if ('named_date' in slot) return formatNamedDay(slot.named_date, language, true);
    if ('moment' in slot) return formatDayAndTime(slot.moment, language);
    if ('time' in slot) return formatClock(slot.time, language);
    if ('clock' in slot) return formatTimeOfDay(slot.clock, language);
    if ('list' in slot) return joinNames(slot.list.map((one) => String(inWords(one))), t);
    const days = slot.days.map((day) => formatLongDay(localDateKey(new Date(day)), language));
    return joinNames(days, t);
  };
  let said = '';
  for (const sentence of message) {
    const slots = 'words' in sentence ? [] : Object.entries(sentence.slots);
    const filled = slots.map(([name, slot]) => [name, inWords(slot)] as const);
    const next = (
      'words' in sentence ? sentence.words : t(sentence.key, Object.fromEntries(filled))
    ).trim();
    if (said !== '') said += /[.!?\u2026]$/.test(said) ? ' ' : '. ';
    const isItsOwn = filled.some(([, value]) => String(value).endsWith('..'));
    said += isItsOwn ? next : next.replace(/([^.])\.\.$/, '$1.');
  }
  return said;
}
