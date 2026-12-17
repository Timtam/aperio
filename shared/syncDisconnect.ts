/** The part of the sync card's summary the question before disconnecting
 *  reads (desktop and phone `SyncAdapterSummary`). */
export type DisconnectSummary = { removes_account: boolean };

/**
 * The message key for the question before disconnecting the sync target.
 *
 * Disconnecting deletes the account only where it holds the target and
 * nothing else (`removes_account`, decided in the core). The built-in store
 * and an account that also holds calendars stay, and the question says so.
 * Without a summary the question warns that the account goes: the stricter
 * text is the one that cannot mislead.
 */
export function disconnectConfirmKey(summary: DisconnectSummary | null): string {
  return summary && !summary.removes_account
    ? 'dialogs.settings.sync.adapterDisconnectConfirmKeep'
    : 'dialogs.settings.sync.adapterDisconnectConfirm';
}
