import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';

import i18n from '../i18n';
import { PluginsPanel } from './PluginsPanel';

const plugin = {
  id: 'com.example.kalender',
  name: 'Beispielkalender',
  version: '1.0.0',
  author: null,
  description: null,
  bundled: false,
  enabled: true,
  capabilities: [],
};
const loaded = vi.hoisted(() => ({ plugins: [] as unknown[] }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((command: string) =>
    Promise.resolve(command === 'list_plugins' ? loaded.plugins : []),
  ),
}));

describe('PluginsPanel', () => {
  it('says that no plugin is installed, without an empty list to land in', async () => {
    loaded.plugins = [];
    render(<PluginsPanel />);
    await screen.findByText(i18n.t('dialogs.settings.plugins.empty'));
    expect(screen.queryByRole('listbox')).toBeNull();
  });

  it('lists the installed ones under one heading', async () => {
    loaded.plugins = [plugin];
    render(<PluginsPanel />);
    const option = await screen.findByRole('option', { name: /Beispielkalender/ });
    expect(option.getAttribute('aria-label') ?? option.textContent).toMatch(/1\.0\.0/);
    expect(screen.getAllByRole('listbox')).toHaveLength(1);
  });
});
