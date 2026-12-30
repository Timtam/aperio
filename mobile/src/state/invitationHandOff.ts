import type { MailHanded } from '@aperio/shared';

/**
 * How far the phone knows a mail to have got (DESIGN-invitation-file.md, stage 5):
 * - `sent`, `draft`, `abandoned`: the mail composer said so (iOS);
 * - `taken`: a mail app has it and says nothing more (Android);
 * - `shared`: no mail account, the share sheet passed the file on (iOS);
 * - `offered`: no mail account, the share sheet got the file and says nothing more (Android);
 * - `unsupported`: nothing on the device can take it;
 * - `failed`: the device did not even open what was to take it.
 */
export type Handed = MailHanded['handed'];

export interface HandOffDeps {
  isMailAvailable: () => Promise<boolean>;
  compose: (options: {
    recipients: string[];
    subject: string;
    attachments: string[];
  }) => Promise<{ status: string }>;
  /** Whether the device can share a file at all. */
  canShare: () => Promise<boolean>;
  /** Opens the share sheet with the file and says what became of it, where
   *  the platform says so. */
  share: (content: { url: string; title: string }) => Promise<'shared' | 'dismissed' | 'unknown'>;
}

/** A filesystem path as the URI the composer and the share sheet read. */
export function fileUri(path: string): string {
  return path.startsWith('file://') ? path : `file://${path}`;
}

/**
 * Hand the written invitation to the mail composer: a new mail to its
 * recipients, `subject` as the subject, the file attached; the user writes
 * the text there, in the guests' language (E3). Without a mail account the
 * share sheet offers the file instead.
 */
export async function handInvitationWith(
  file: { path: string; mail: { recipients: readonly { address: string }[] } },
  subject: string,
  deps: HandOffDeps,
): Promise<Handed> {
  try {
    return { kind: await handed(file, subject, deps) };
  } catch (err) {
    return { kind: 'failed', message: err instanceof Error ? err.message : String(err) };
  }
}

async function handed(
  file: Parameters<typeof handInvitationWith>[0],
  subject: string,
  deps: HandOffDeps,
): Promise<Exclude<Handed['kind'], 'failed' | 'saved'>> {
  const uri = fileUri(file.path);
  if (await deps.isMailAvailable()) {
    const result = await deps.compose({
      recipients: file.mail.recipients.map((r) => r.address),
      subject,
      attachments: [uri],
    });
    switch (result.status) {
      case 'sent':
        return 'sent';
      case 'saved':
        return 'draft';
      case 'cancelled':
        return 'abandoned';
      default:
        return 'taken';
    }
  }
  if (await deps.canShare()) {
    const shared = await deps.share({ url: uri, title: subject });
    return shared === 'shared' ? 'shared' : shared === 'dismissed' ? 'abandoned' : 'offered';
  }
  return 'unsupported';
}
