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

/**
 * A sync failure in words, by its stable code (`SyncError::code()` and the codes of
 * `sync_target::Refusal` in the core).
 *
 * Everything the user can do nothing about, a `protocol` or `internal` failure, keeps the
 * engine's own `message`. A generic "something went wrong" would be shorter and would cost
 * the one detail that makes a report useful.
 */
export function syncErrorText(code: string | null, message: string, t: Translate): string {
  switch (code) {
    case 'auth':
      return t('dialogs.settings.sync.errorAuth');
    case 'host_key_changed':
      return t('dialogs.settings.sync.adapterSftpHostKeyMismatch');
    case 'host_key_not_trusted':
      return t('dialogs.settings.sync.targetHostKeyUntrusted');
    case 'io':
      return t('dialogs.settings.sync.errorIo');
    case 'network':
      return t('dialogs.settings.sync.errorNetwork');
    case 'not_found':
      return t('dialogs.settings.sync.errorNotFound');
    case 'plugin_missing':
      return t('dialogs.settings.sync.targetPluginMissing');
    case 'encryption_required':
      return t('dialogs.settings.sync.errorEncryption');
    case 'encryption_key_mismatch':
      return t('dialogs.settings.sync.errorKeyMismatch');
    case 'decryption_failed':
      return t('dialogs.settings.sync.errorDecryption');
    case 'schema_too_old':
      return t('dialogs.settings.sync.errorSchemaTooOld');
    case 'already_running':
      return t('dialogs.settings.sync.errorAlreadyRunning');
    default:
      return message;
  }
}

/** Whether a refused choice of a sync account is answered with the passphrase of the dataset
 *  there: this device holds a key of another one, or the passphrase just given does not open
 *  it either. */
export function needsDatasetPassphrase(code: string | null, passphrase?: string): boolean {
  return (
    code === 'encryption_key_mismatch' || (code === 'decryption_failed' && Boolean(passphrase))
  );
}
