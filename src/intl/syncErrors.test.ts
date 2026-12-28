import { describe, expect, it } from 'vitest';
import {
  fingerprintDeclined,
  needsDatasetPassphrase,
  needsFingerprint,
  serverToConfirm,
  syncErrorText,
} from '@aperio/shared';

import de from '../../locales/de/translation.json';
import en from '../../locales/en/translation.json';

const words = (code: string | null, message = 'as the engine says') =>
  syncErrorText(code, message, (key) => key.replace('dialogs.settings.sync.', ''));

describe('a sync failure in words', () => {
  it('has a sentence for every code the user can act on, in both languages', () => {
    for (const code of [
      'auth',
      'io',
      'network',
      'not_found',
      'plugin_missing',
      'encryption_required',
      'encryption_key_mismatch',
      'decryption_failed',
      'schema_too_old',
      'already_running',
      'host_key_changed',
      'host_key_not_trusted',
    ]) {
      const key = words(code);
      for (const texts of [de, en]) {
        const known: Record<string, unknown> = texts.dialogs.settings.sync;
        expect(typeof known[key], `${code}: ${key}`).toBe('string');
      }
    }
  });

  it('keeps the words of the engine for everything else', () => {
    expect(words('internal')).toBe('as the engine says');
    expect(words(null)).toBe('as the engine says');
  });

});

describe('the fingerprint of a server', () => {
  // The words of `SyncError::host_key_changed` and of the two refusals in the core.
  const changed = 'authentication failed: host key mismatch for nas:22 — stored a, server';
  const unknown = 'the host key for nas:2222 has not been trusted on this device';

  it('is asked about where none or another one was confirmed', () => {
    expect(['host_key_changed', 'host_key_not_trusted'].map(needsFingerprint)).toEqual([
      true,
      true,
    ]);
    expect(needsFingerprint('auth')).toBe(false);
    expect(serverToConfirm('host_key_changed', changed)).toBe('nas:22');
    expect(serverToConfirm('host_key_not_trusted', unknown)).toBe('nas:2222');
    expect(serverToConfirm('auth', changed)).toBeNull();
  });

  it('says why the target cannot be used without it', () => {
    const t = (key: string) => key.replace('dialogs.settings.sync.', '');
    expect(fingerprintDeclined(true, t)).toBe('sftpTrustCancelled adapterSftpHostKeyMismatch');
    expect(fingerprintDeclined(false, t)).toBe('sftpTrustCancelled targetHostKeyUntrusted');
  });
});

describe('the passphrase of the dataset', () => {
  it('is asked where the key of this device does not open it', () => {
    expect(needsDatasetPassphrase('encryption_key_mismatch')).toBe(true);
    expect(needsDatasetPassphrase('decryption_failed', 'tried')).toBe(true);
    expect(needsDatasetPassphrase('decryption_failed')).toBe(false);
    expect(needsDatasetPassphrase('network', 'tried')).toBe(false);
  });
});
