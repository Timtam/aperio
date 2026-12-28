import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { AnnouncerProvider } from '../../a11y/Announcer';
import { SyncTargetAccountPicker } from './SyncTargetAccountPicker';

/**
 * Choosing another account as the sync target, where its target already holds
 * a dataset this device is not on: the next round merges this device's data
 * with it. Asked first, naming the account, the dataset's state and devices;
 * nothing is chosen before the answer (Toni, 2026-11-30: "Sync-Konto wechseln
 * fragt", "Zusammenführen erfragen").
 */

const { invokeMock, target } = vi.hoisted(() => {
  const target: { preview: unknown; untrusted: boolean; changedKey: boolean } = {
    preview: { kind: 'empty' },
    untrusted: false,
    changedKey: false,
  };
  const invokeMock = vi.fn((command: string, _payload?: unknown) => {
    void _payload;
    switch (command) {
      case 'list_accounts':
        return Promise.resolve([
          { id: 'acc-nc', display_name: 'Nextcloud', adapter_kind: 'webdav' },
        ]);
      case 'list_adapter_kinds':
        return Promise.resolve([
          { kind: 'webdav', label: 'WebDAV', offered: true, implicit: false, can_sync: true },
        ]);
      case 'preview_sync_account':
        // An SFTP key not confirmed yet refuses the first preview.
        if (target.untrusted) {
          target.untrusted = false;
          return Promise.reject({ code: 'host_key_not_trusted', message: 'not trusted' });
        }
        if (target.changedKey) {
          return Promise.reject({ code: 'host_key_changed', message: 'another key' });
        }
        return Promise.resolve(target.preview);
      case 'preview_sync_account_host_key':
        if (target.changedKey) {
          return Promise.resolve({
            host_port: 'nc.example:22',
            fingerprint: 'SHA256:new',
            status: { kind: 'changed', stored: 'SHA256:old' },
          });
        }
        return Promise.resolve({ host_port: 'nc.example:22', status: { kind: 'unchanged' } });
      case 'select_sync_account':
        return Promise.resolve(null);
      default:
        return Promise.resolve(null);
    }
  });
  return { invokeMock, target };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../state/dialogStateContext', () => ({
  useDialogState: () => ({ openAccounts: () => {}, dataVersion: 0 }),
}));
vi.mock('../../state/settingsNavContext', () => ({ useSettingsNav: () => null }));

const EXISTING = {
  kind: 'existing',
  schema_version: 1,
  min_app_version: '0.1.0',
  snapshot_timestamp: '2026-11-20T08:00:00Z',
  e2e_enabled: false,
  devices: [{ id: 'aaaaaaaa1111', name: 'Laptop', is_this_device: false }],
  compatibility: { kind: 'ok' },
};

const called = (command: string) => invokeMock.mock.calls.filter((c) => c[0] === command);

async function show() {
  const onChanged = vi.fn();
  render(
    <div id="app-root">
      <AnnouncerProvider>
        <SyncTargetAccountPicker currentAccountId={null} active={null} onChanged={onChanged} />
      </AnnouncerProvider>
    </div>,
  );
  const use = await screen.findByRole('button', { name: /Nextcloud/ });
  return { use, onChanged };
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  target.preview = { kind: 'empty' };
  target.untrusted = false;
  target.changedKey = false;
});

describe('SyncTargetAccountPicker → a dataset already on the target', () => {
  it('asks before merging, naming the account, and chooses nothing on Abbrechen', async () => {
    target.preview = EXISTING;
    const { use, onChanged } = await show();
    fireEvent.click(use);
    const question = await screen.findByRole('dialog', {
      name: 'Mit diesem Datensatz zusammenführen?',
    });
    expect(question.textContent).toMatch(/Bei Nextcloud liegt bereits ein Aperio-Datensatz/);
    expect(called('select_sync_account')).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(called('select_sync_account')).toHaveLength(0);
    expect(onChanged).not.toHaveBeenCalled();
  });

  it('chooses the account once the answer is yes', async () => {
    target.preview = EXISTING;
    const { use, onChanged } = await show();
    fireEvent.click(use);
    const question = await screen.findByRole('dialog', {
      name: 'Mit diesem Datensatz zusammenführen?',
    });
    fireEvent.click(within(question).getByRole('button', { name: 'Verbinden' }));
    await waitFor(() => expect(called('select_sync_account')).toHaveLength(1));
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
  });

  it('lands on the account after a No that came from the fingerprint gesture', async () => {
    // The refusal offers the fingerprint check; its return asks, and the
    // check's button is gone by then: No must not leave the focus nowhere.
    target.preview = EXISTING;
    target.untrusted = true;
    const { use } = await show();
    fireEvent.click(use);
    const check = await screen.findByRole('button', { name: 'Fingerabdruck von Nextcloud prüfen' });
    check.focus();
    fireEvent.click(check);
    const question = await screen.findByRole('dialog', {
      name: 'Mit diesem Datensatz zusammenführen?',
    });
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole('button', { name: /Nextcloud/ })),
    );
    expect(called('select_sync_account')).toHaveLength(0);
  });

  it('shows the old and the new fingerprint where the key changed', async () => {
    target.changedKey = true;
    const { use } = await show();
    fireEvent.click(use);
    const check = await screen.findByRole('button', { name: 'Fingerabdruck von Nextcloud prüfen' });
    fireEvent.click(check);
    const question = await screen.findByRole('dialog');
    expect(question.textContent).toContain('SHA256:old');
    expect(question.textContent).toContain('SHA256:new');
    // Declined: the warning stays, not "never confirmed".
    fireEvent.click(within(question).getByRole('button', { name: /Abbrechen|Nicht/ }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(document.body.textContent).toContain('Der Host-Schlüssel des Servers hat sich');
    expect(document.body.textContent).not.toContain('noch nicht bestätigt');
    expect(called('select_sync_account')).toHaveLength(0);
  });

  it('chooses an empty target without asking', async () => {
    const { use } = await show();
    fireEvent.click(use);
    await waitFor(() => expect(called('select_sync_account')).toHaveLength(1));
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
