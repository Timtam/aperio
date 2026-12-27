import { describe, expect, it } from 'vitest';

import { contactLossQuestion, contactOriginalSentence, type ContactPart } from '@aperio/shared';

import i18n from '../i18n';

const de = i18n.getFixedT('de');
const en = i18n.getFixedT('en');
const day = (key: string) => `<${key}>`;
const move = { name: 'Ada Lovelace', book: 'Arbeit' };

describe('contactLossQuestion', () => {
  it('asks nothing where nothing is lost', () => {
    expect(contactLossQuestion({ ...move, losses: [] }, de, day)).toBeNull();
  });

  it('names what the new book has no place for, by the words of the editor', () => {
    const losses = [
      { part: 'emails' as const, values: ['ada@example.org', 'a@example.org'] },
      { part: 'anniversary' as const, values: ['1835-07-08'] },
    ];
    const asked = contactLossQuestion({ ...move, losses }, de, day);
    expect(asked?.title).toBe('Kontakt verschieben');
    expect(asked?.confirm).toBe('Verschieben');
    expect(asked?.message).toMatch(/^„Arbeit“ kann nicht alles von Ada Lovelace behalten\./);
    expect(asked?.message).toContain(': ada@example.org; a@example.org.');
    expect(asked?.message).toContain(': <1835-07-08>.');
    expect(asked?.message).toMatch(/Trotzdem verschieben\?$/);
  });

  it('has a word for every part in both languages', () => {
    const parts: ContactPart[] = [
      'display-name',
      'name-prefix',
      'name-suffix',
      'organization',
      'emails',
      'phone-numbers',
      'urls',
      'addresses',
      'anniversary',
      'notes',
      'members',
      'photo',
    ];
    const losses = parts.map((part) => ({ part, values: ['1835-07-08'] }));
    for (const t of [de, en]) {
      const message = contactLossQuestion({ ...move, losses }, t, day)?.message;
      expect(message).not.toMatch(/dialogs\.|undefined/);
    }
  });
});

describe('contactOriginalSentence', () => {
  const names: Record<string, string> = { privat: 'Privat' };
  const said = (deletion: 'kept' | 'busy' | null, members: [] | null = null) => {
    const original_left_in = deletion && { container: 'privat', deletion };
    const moved = { display_name: 'Ada', members, original_left_in };
    return contactOriginalSentence(moved, (id) => names[id], de);
  };

  it('says where the original still stands, and why', () => {
    expect(said(null)).toBeNull();
    expect(said('kept')).toMatch(/ohne Foto.*Original in „Privat“ stehen lassen/);
    expect(said('kept', [])).toMatch(/nicht mit allen Mitgliedern.*in „Privat“ stehen/);
    expect(said('busy')).toMatch(/Ada.*Privat/);
  });
});
