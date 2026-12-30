import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { HostEvent } from '@aperio/shared';
import { soon } from '@aperio/shared/testing/soon';

/**
 * The desktop's one way to the host: every call goes through the command
 * `host_call`, its arguments and its answer as JSON, and what the host tells by
 * itself arrives as the event `host-event`. The other tests stand in for this
 * file (`__mocks__/host.ts`), so its own names are held here.
 */

const { invokeMock, tauri } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  tauri: { listens: true, heard: {} as Record<string, (event: { payload: unknown }) => void> },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, listener: (event: { payload: unknown }) => void) => {
    if (!tauri.listens) return Promise.reject(new Error('no Tauri here'));
    tauri.heard[name] = listener;
    return Promise.resolve(() => {});
  },
}));
vi.unmock('./host');

/** The door as the app opens it, with the shared modules it is installed in. */
async function opened() {
  vi.resetModules();
  const shared = await import('@aperio/shared');
  await import('./host');
  return shared;
}

beforeEach(() => {
  invokeMock.mockReset();
  tauri.listens = true;
  tauri.heard = {};
});

describe("the desktop's way to the host", () => {
  it('asks through one command, and reads what it answers', async () => {
    const { hostCall } = await opened();
    invokeMock.mockResolvedValue('{"ok":{"id":"e1"}}');
    await expect(hostCall('get_event_by_id', { id: 'e1', calendar_id: 'c1' })).resolves.toEqual({
      id: 'e1',
    });
    expect(invokeMock.mock.calls).toEqual([
      ['host_call', { name: 'get_event_by_id', arguments: '{"id":"e1","calendar_id":"c1"}' }],
    ]);
  });

  it('refuses with the words and the code of the host', async () => {
    const { hostCall } = await opened();
    invokeMock.mockResolvedValue('{"error":{"code":"not_found","message":"gone"}}');
    const refused = await hostCall('list_calendars').catch((err: unknown) => err);
    expect(refused).toBeInstanceOf(Error);
    expect(refused).toMatchObject({ code: 'not_found', message: 'gone' });
  });

  it('passes on what the host tells by itself', async () => {
    const { onHostEvent } = await opened();
    const told = vi.fn();
    onHostEvent('settings', told);
    const event: HostEvent = { kind: 'settings', of: ['calendar.weekStart'] };
    tauri.heard['host-event']({ payload: event });
    expect(told).toHaveBeenCalledWith(['calendar.weekStart']);
  });

  it('opens where nothing can be heard, and says so', async () => {
    tauri.listens = false;
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const { hostCall } = await opened();
    await soon(() => expect(warn).toHaveBeenCalledTimes(1));
    invokeMock.mockResolvedValue('{"ok":[]}');
    await expect(hostCall('list_calendars')).resolves.toEqual([]);
    warn.mockRestore();
  });
});
