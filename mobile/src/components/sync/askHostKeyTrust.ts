import type { HostKeyPreview } from '../../api/sync';
import { askNative } from '../askNative';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * The §19.5 fingerprint decision in a native alert (Toni, 2026-11-30: native
 * pop-ups for decisions; he checks on the device that VoiceOver lets the
 * fingerprint be read character by character there). The message carries
 * what the app dialog showed as fields: the server, the stored fingerprint
 * where it changed, the one presented, and how to check it. A changed key is
 * the destructive answer. Shared by the account picker and the connect form,
 * which pin to the same store, keyed by host:port.
 */
export function askHostKeyTrust(
  hostPort: string,
  preview: HostKeyPreview,
  t: Translate,
): Promise<boolean> {
  const changed = preview.status.kind === 'changed';
  const lines = [
    t(changed ? 'dialogs.settings.sync.sftpTrustChangedBody' : 'dialogs.settings.sync.sftpTrustNewBody'),
    `${t('dialogs.settings.sync.sftpTrustHostLabel')}: ${hostPort}`,
    ...(preview.status.kind === 'changed'
      ? [`${t('dialogs.settings.sync.sftpTrustStoredLabel')}: ${preview.status.stored}`]
      : []),
    `${t('dialogs.settings.sync.sftpTrustPresentedLabel')}: ${preview.fingerprint}`,
    t('dialogs.settings.sync.sftpTrustVerifyHint'),
  ];
  return askNative(
    {
      title: t(
        changed
          ? 'dialogs.settings.sync.sftpTrustChangedTitle'
          : 'dialogs.settings.sync.sftpTrustNewTitle',
      ),
      message: lines.join('\n\n'),
      confirm: t(
        changed
          ? 'dialogs.settings.sync.sftpTrustAcceptChanged'
          : 'dialogs.settings.sync.sftpTrustAcceptNew',
      ),
    },
    t('dialogs.settings.sync.sftpTrustCancel'),
    changed,
  );
}
