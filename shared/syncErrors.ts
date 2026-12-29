import { coreRule } from './core';
import { say } from './say';

type Translate = (key: string) => string;

/** Whether a refused target is answered with the fingerprint question (§19.5): this device has
 *  confirmed no host key of the server yet, or another one than the server shows now. */
export function needsFingerprint(code: string | null): boolean {
  return code === 'host_key_not_trusted' || code === 'host_key_changed';
}

/** The server such a refusal names, as `host:port`; `null` for any other failure. */
export function serverToConfirm(code: string | null, message: string): string | null {
  if (!needsFingerprint(code)) return null;
  return message.match(/host key (?:mismatch )?for (\S+)/)?.[1] ?? null;
}

/** What is said where the user does not confirm the fingerprint: the key confirmed before
 *  stays, and why the target cannot be used. One sentence, so neither half is lost. */
export function fingerprintDeclined(changed: boolean, t: Translate): string {
  const why = syncErrorText(changed ? 'host_key_changed' : 'host_key_not_trusted', '', t);
  return `${t('dialogs.settings.sync.sftpTrustCancelled')} ${why}`;
}

/** Why the sync failed, or a place for it was refused, in words (`cal_core::sync_failure`). */
export const syncErrorText = (code: string | null, message: string, t: Translate): string =>
  say(coreRule('sync_failure', code, message), t);

/** Whether a refused choice of a sync account is answered with the passphrase of the dataset
 *  there: this device holds a key of another one, or the passphrase just given does not open
 *  it either. */
export function needsDatasetPassphrase(code: string | null, passphrase?: string): boolean {
  return (
    code === 'encryption_key_mismatch' || (code === 'decryption_failed' && Boolean(passphrase))
  );
}
