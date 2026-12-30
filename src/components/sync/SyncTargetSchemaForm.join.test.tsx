import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { AnnouncerProvider } from '../../a11y/Announcer';
import { SyncTargetSchemaForm } from './SyncTargetSchemaForm';
import { accountForm, field } from '../../testing/accounts';
import { words } from '../../testing/removals';

/**
 * The first-launch wizard's sync step: connecting to a target that already
 * holds a dataset joins it, and this device takes over what it holds. Asked
 * first, naming the dataset's state and devices; nothing is written before
 * the answer (Toni, 2026-11-30: "Sync-Datensatz beitreten").
 */

const { invokeMock, target } = vi.hoisted(() => {
  const target: { preview: unknown; form: unknown; refused: unknown } = {
    preview: { kind: 'empty' },
    form: null,
    refused: null,
  };
  const invokeMock = vi.fn((command: string, _payload?: unknown) => {
    void _payload;
    switch (command) {
      case 'list_adapter_kinds':
        return Promise.resolve([
          { kind: 'webdav', label: 'WebDAV', offered: true, implicit: false, can_sync: true },
        ]);
      case 'account_form':
        return Promise.resolve(target.form);
      case 'account_refused':
        return Promise.resolve(target.refused);
      case 'preview_sync_target_values':
        return Promise.resolve(target.preview);
      case 'accept_remote_dataset_values':
      case 'adopt_local_dataset_values':
        return Promise.resolve(null);
      case 'list_accounts':
      case 'list_accounts_missing_credentials':
        return Promise.resolve([]);
      default:
        return Promise.resolve(null);
    }
  });
  return { invokeMock, target };
});

target.form = accountForm({ fields: [field('url', 'Adresse', { kind: 'url' })] });

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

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

async function show(onConnected = vi.fn()) {
  render(
    <div id="app-root">
      <AnnouncerProvider>
        <SyncTargetSchemaForm onConnected={onConnected} />
      </AnnouncerProvider>
    </div>,
  );
  const connect = await screen.findByRole('button', { name: 'Dieses Ziel verbinden' });
  // The adapter's form is in: a press before it does nothing.
  await screen.findByLabelText('Adresse');
  return { connect, onConnected };
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  target.preview = { kind: 'empty' };
  target.refused = null;
});

describe('SyncTargetSchemaForm → joining a dataset that is already there', () => {
  it('asks before joining, and joins nothing on Abbrechen', async () => {
    target.preview = EXISTING;
    const { connect, onConnected } = await show();
    fireEvent.click(connect);
    const question = await screen.findByRole('dialog', { name: 'Diesem Datensatz beitreten?' });
    expect(question.textContent).toMatch(/Geräte?: Laptop/);
    expect(called('accept_remote_dataset_values')).toHaveLength(0);
    const cancel = within(question).getByRole('button', { name: 'Abbrechen' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    fireEvent.click(cancel);
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Diesem Datensatz beitreten?' })).toBeNull(),
    );
    expect(called('accept_remote_dataset_values')).toHaveLength(0);
    expect(onConnected).not.toHaveBeenCalled();
    // The old warning sentence is gone; what is there stays as information.
    expect(document.body.textContent).not.toMatch(/Verbinden tritt ihm bei/);
  });

  it('joins once the answer is yes', async () => {
    target.preview = EXISTING;
    const { connect, onConnected } = await show();
    fireEvent.click(connect);
    const question = await screen.findByRole('dialog', { name: 'Diesem Datensatz beitreten?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Beitreten' }));
    await waitFor(() => expect(called('accept_remote_dataset_values')).toHaveLength(1));
    await waitFor(() => expect(onConnected).toHaveBeenCalledWith(expect.objectContaining({ joined: true })));
  });

  it('looks at no target while the form lacks something, and lands on what', async () => {
    target.refused = words('Bitte fülle „Adresse“ aus.');
    const { connect, onConnected } = await show();
    fireEvent.click(connect);
    const why = await screen.findByText('Bitte fülle „Adresse“ aus.');
    await waitFor(() => expect(document.activeElement).toBe(why));
    const save = {
      form: { opens: 'new', adapter_kind: 'webdav' },
      name: null,
      values: { url: '' },
    };
    expect(called('account_refused')).toEqual([['account_refused', { save, lang: 'de' }]]);
    expect(called('preview_sync_target_values')).toHaveLength(0);
    expect(onConnected).not.toHaveBeenCalled();
  });

  it('starts a new dataset on an empty target without asking', async () => {
    const { connect, onConnected } = await show();
    fireEvent.click(connect);
    await waitFor(() => expect(called('adopt_local_dataset_values')).toHaveLength(1));
    expect(screen.queryByRole('dialog')).toBeNull();
    await waitFor(() => expect(onConnected).toHaveBeenCalledWith(expect.objectContaining({ joined: false })));
  });
});
