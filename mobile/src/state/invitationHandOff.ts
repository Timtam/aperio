/**
 * What became of an invitation the phone handed on (DESIGN-invitation-file.md,
 * stage 5):
 * - `sent`, `draft`, `cancelled`: the mail composer said so (iOS);
 * - `handed`: a mail app took it and says nothing more (Android);
 * - `shared`: no mail account, the share sheet passed the file on (iOS);
 * - `offered`: no mail account, the share sheet got the file and says
 *   nothing more (Android);
 * - `noMail`: nothing on the device can take it.
 *
 * Pure: the platform pieces come in as `HandOffDeps` (`handInvitation.ts`
 * puts in the native ones), so the rule runs under the desktop's tests.
 */
export type InvitationHanded =
  | 'sent'
  | 'draft'
  | 'cancelled'
  | 'handed'
  | 'shared'
  | 'offered'
  | 'noMail';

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
  file: { path: string; recipients: readonly { address: string }[] },
  subject: string,
  deps: HandOffDeps,
): Promise<InvitationHanded> {
  const uri = fileUri(file.path);
  if (await deps.isMailAvailable()) {
    const result = await deps.compose({
      recipients: file.recipients.map((r) => r.address),
      subject,
      attachments: [uri],
    });
    switch (result.status) {
      case 'sent':
        return 'sent';
      case 'saved':
        return 'draft';
      case 'cancelled':
        return 'cancelled';
      default:
        return 'handed';
    }
  }
  if (await deps.canShare()) {
    const shared = await deps.share({ url: uri, title: subject });
    return shared === 'shared' ? 'shared' : shared === 'dismissed' ? 'cancelled' : 'offered';
  }
  return 'noMail';
}
