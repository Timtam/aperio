import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { SyncStanding } from '@aperio/shared';

import { aStanding, failedWith } from '@aperio/shared/testing/syncStanding';

const h = vi.hoisted(() => ({
  standing: null as unknown,
  openSettings: vi.fn(),
  openSyncConflicts: vi.fn(),
}));
vi.mock('../state/useSync', () => ({
  useSyncNews: () => {},
  useSyncStanding: () => h.standing,
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openSettings: h.openSettings,
    openSyncConflicts: h.openSyncConflicts,
  }),
}));

import { SyncStatusIndicator } from './SyncStatusIndicator';

function pressed(standing: SyncStanding | null, name: string) {
  h.standing = standing;
  const { unmount } = render(<SyncStatusIndicator />);
  fireEvent.click(screen.getByRole('button', { name }));
  unmount();
}

describe('SyncStatusIndicator', () => {
  it('names how the sync stands and leads to what can be done', () => {
    pressed(null, 'Sync-Status: Sync deaktiviert. Sync-Einstellungen öffnen.');
    pressed(aStanding(), 'Sync-Status: Synchronisiert. Sync-Einstellungen öffnen.');
    pressed(
      failedWith('network', 'noConnection', 'errorNetwork'),
      'Sync-Status: Keine Verbindung. Sync-Einstellungen öffnen.',
    );
    expect(h.openSettings.mock.calls).toEqual([['sync'], ['sync'], ['sync']]);
    const conflict = aStanding({
      conflicts: 2,
      tone: 'conflict',
      label: [{ key: 'syncStatus.conflict', slots: { count: 2 } }],
    });
    pressed(conflict, 'Sync-Status: 2 Konflikte. Konflikte ansehen.');
    expect(h.openSyncConflicts).toHaveBeenCalledTimes(1);
  });
});
