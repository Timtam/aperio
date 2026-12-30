import { describe, expect, it } from 'vitest';

import { ADDRESS_LABELS, channelLabelText, knownLabel, primaryChannelValue } from './index';
import i18n from './testing/i18n';

const t = i18n.getFixedT('de') as (key: string) => string;

describe('contact channels', () => {
  it('folds provider spellings onto the offered labels', () => {
    // Exchange says "cell", Graph says "business", a German vCard says
    // "privat" — all three are the same picker entry, and a contact that
    // arrives with one must not look like it carries a custom label.
    expect(knownLabel('CELL')).toBe('mobile');
    expect(knownLabel('Business')).toBe('work');
    expect(knownLabel('privat')).toBe('home');
  });

  it('keeps a word it does not know as a custom label', () => {
    expect(knownLabel('Ferienhaus')).toBeNull();
    expect(channelLabelText('Ferienhaus', t)).toBe('Ferienhaus');
  });

  it('has no words for one without a label', () => {
    expect(knownLabel('')).toBeNull();
    expect(channelLabelText('', t)).toBeNull();
  });

  it('offers an address no label only a phone number has', () => {
    expect(ADDRESS_LABELS).toEqual(['home', 'work', 'other']);
  });

  it('takes the first non-empty value as the primary one', () => {
    expect(primaryChannelValue([{ value: '' }, 'zweite@example.com'])).toBe(
      'zweite@example.com',
    );
    expect(primaryChannelValue([])).toBeNull();
    expect(primaryChannelValue(undefined)).toBeNull();
  });
});
