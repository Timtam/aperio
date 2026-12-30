import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

import {
  inOneLanguage,
  namesOfAdapters,
  saidTwice,
  unknownTexts,
} from '@aperio/shared/testing/texts';

import de from '../../locales/de.json';
import en from '../../locales/en.json';

describe('the texts only this app says', () => {
  it('are there in both languages', () => {
    expect(inOneLanguage(de, en)).toEqual([]);
  });

  it('are not among the texts for everybody', () => {
    expect(saidTwice(de)).toEqual([]);
  });

  it('leave the names of adapters to their manifests', () => {
    expect(namesOfAdapters(de)).toEqual([]);
  });

  it('hold each that is named here, with those for everybody', () => {
    expect(unknownTexts(join(__dirname, '..'), de)).toEqual([
      // What is stored by these names is no text.
      'state/useSidebarCollapse.ts: sidebar.collapsed',
      'state/useSidebarExpansion.ts: sidebar.expansion',
    ]);
  });
});
