import { describe, expect, it } from 'vitest';
import { disconnectConfirmKey } from '@aperio/shared';

import de from '../../locales/de/translation.json';
import en from '../../locales/en/translation.json';

/** The string a dotted key names in a translation file, or undefined. */
function lookup(file: unknown, key: string): unknown {
  return key.split('.').reduce<unknown>(
    (node, part) => (node as Record<string, unknown> | undefined)?.[part],
    file,
  );
}

// The question before disconnecting the sync target says whether the account
// goes. Desktop and phone both ask through this one choice.
describe('disconnectConfirmKey', () => {
  it('says the account stays where disconnecting keeps it', () => {
    expect(disconnectConfirmKey({ removes_account: false })).toBe(
      'dialogs.settings.sync.adapterDisconnectConfirmKeep',
    );
  });

  it('warns that the account goes where disconnecting deletes it', () => {
    expect(disconnectConfirmKey({ removes_account: true })).toBe(
      'dialogs.settings.sync.adapterDisconnectConfirm',
    );
  });

  it('warns without a summary rather than promise that anything stays', () => {
    expect(disconnectConfirmKey(null)).toBe('dialogs.settings.sync.adapterDisconnectConfirm');
  });

  it('names a text in both languages for every answer', () => {
    for (const removes of [true, false]) {
      const key = disconnectConfirmKey({ removes_account: removes });
      for (const file of [en, de]) {
        expect(typeof lookup(file, key), key).toBe('string');
      }
    }
  });
});
