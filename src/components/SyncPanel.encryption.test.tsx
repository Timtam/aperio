import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { AnnouncerProvider } from '../a11y/Announcer';
import i18n from '../i18n';
import { SyncPanel } from './SyncPanel';

/**
 * Switching the encryption swaps the section it was switched in, and it may
 * wait for a round for minutes. The button pressed keeps the focus until then,
 * nothing else can be changed meanwhile, and where the section goes the focus
 * lands on the line that says how it is now, not on the page's body, where a
 * screen reader has nothing to read.
 */

const status = () => ({
  configured: true,
  in_flight: false,
  last_synced_at: null,
  interval_minutes: 5,
  e2e_enabled: h.encrypted,
  schema_too_old: false,
  min_app_version_required: null,
  sustained_failure: false,
  stale_device_since: null,
  last_error_code: null,
});

const h = vi.hoisted(() => ({
  encrypted: false,
  done: null as null | (() => void),
  refused: null as null | (() => void),
  compactions: 0,
  told: (_: { payload: unknown }) => {},
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (command: string) => {
    switch (command) {
      case 'get_sync_status':
        return Promise.resolve(status());
      case 'enable_sync_encryption':
        return new Promise((resolve, reject) => {
          h.done = () => {
            h.encrypted = true;
            resolve({ logs_rewritten: 2, snapshot_rewritten: true });
          };
          h.refused = () => reject({ code: 'network', message: 'reset' });
        });
      case 'disable_sync_encryption':
        // Everything is written over but `meta.json`: nothing encrypts here any
        // more, and the switch failed.
        h.encrypted = false;
        return Promise.reject({ code: 'network', message: 'reset' });
      case 'compact_now':
        h.compactions += 1;
        return Promise.resolve({ gc_waiting_for: [], deleted_logs: 0, stale_devices: 0 });
      case 'get_sync_conflicts_count':
        return Promise.resolve(0);
      case 'list_accounts':
      case 'list_adapter_kinds':
      case 'list_sync_devices':
      case 'list_sync_log_entries':
        return Promise.resolve([]);
      case 'sync_device_name':
        return Promise.resolve({ name: 'Rechner', default_name: 'Rechner', is_custom: false });
      default:
        return Promise.resolve(null);
    }
  },
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, handler: (event: { payload: unknown }) => void) => {
    if (name === 'sync-status') h.told = handler;
    return Promise.resolve(() => {});
  },
  emit: () => Promise.resolve(),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    mode: { kind: 'settings' },
    dataVersion: 0,
    openAccounts: () => {},
    openSyncConflicts: () => {},
    openSyncSchemaTooOld: () => {},
    openSyncStaleResume: () => {},
  }),
}));
vi.mock('../state/settingsNavContext', () => ({ useSettingsNav: () => null }));

const button = (name: string) => screen.getByRole('button', { name });

async function presses(fieldName: string, buttonName: string) {
  vi.spyOn(window, 'confirm').mockReturnValue(true);
  render(
    <AnnouncerProvider>
      <SyncPanel />
    </AnnouncerProvider>,
  );
  const field = await screen.findByLabelText(fieldName);
  fireEvent.change(field, { target: { value: 'correct horse' } });
  const press = button(buttonName);
  act(() => press.focus());
  fireEvent.click(press);
  return press;
}

const enabling = () => presses('Neue Passphrase', 'Verschlüsselung aktivieren');

describe('switching the encryption', () => {
  beforeEach(() => {
    h.encrypted = false;
    h.compactions = 0;
  });

  it('keeps the focus while it runs, and lets nothing else change meanwhile', async () => {
    const pressed = await enabling();
    expect(document.activeElement).toBe(pressed);
    const compact = button('Jetzt kompaktieren');
    expect(compact.getAttribute('aria-disabled')).toBe('true');
    fireEvent.click(compact);
    expect(h.compactions).toBe(0);

    await act(async () => h.refused?.());
    expect(document.activeElement).toBe(pressed);
    fireEvent.click(compact);
    expect(h.compactions).toBe(1);
    await act(async () => {});
  });

  it('lands on the line that says how it is now', async () => {
    const pressed = await enabling();
    await act(async () => h.done?.());
    expect(pressed.isConnected).toBe(false);
    expect(document.activeElement?.textContent).toBe(i18n.t('dialogs.settings.sync.e2eActive'));
  });

  it('keeps the error of a switch-off whose section is gone', async () => {
    h.encrypted = true;
    const pressed = await presses(
      i18n.t('dialogs.settings.sync.passphraseChangeOld'),
      i18n.t('dialogs.settings.sync.disableE2eAction'),
    );
    await act(async () => h.told({ payload: { ...status(), report: null, error: null } }));
    expect(pressed.isConnected).toBe(false);
    expect(document.activeElement?.textContent).toBe(i18n.t('dialogs.settings.sync.e2eInactive'));
    const error = i18n.t('dialogs.settings.sync.errorNetwork');
    expect(document.querySelector('.sync-panel__error')?.textContent).toContain(error);
  });
});
