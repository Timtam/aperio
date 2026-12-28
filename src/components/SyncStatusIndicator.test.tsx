import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';

const sync = vi.hoisted(() => ({ code: 'network' }));
vi.mock('../state/useSync', () => ({
  useSync: () => ({
    status: { configured: true, last_error_code: sync.code },
    lastError: 'failed',
    conflictCount: 0,
  }),
}));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => ({}) }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

import { SyncStatusIndicator } from './SyncStatusIndicator';

afterEach(cleanup);

describe('SyncStatusIndicator', () => {
  it('names what a failed round needs', () => {
    for (const [code, said] of [
      ['network', /Keine Verbindung/],
      ['encryption_required', /Passwort eingeben/],
    ] as const) {
      sync.code = code;
      const { unmount } = render(<SyncStatusIndicator />);
      expect(screen.getByRole('button', { name: said })).toBeTruthy();
      unmount();
    }
  });
});
