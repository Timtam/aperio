import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { hostTold, installHost, type HostEvent } from '@aperio/shared';

// The desktop's way to the host both apps share: one command for every call, and
// one event for all it tells by itself. Set up as the module loads, so whoever
// imports `client.ts` can ask and hears.
installHost((name, argumentsJson) =>
  invoke<string>('host_call', { name, arguments: argumentsJson }),
);

async function hear(): Promise<void> {
  try {
    await listen<HostEvent>('host-event', ({ payload }) => hostTold(payload));
  } catch (err) {
    // A page without Tauri behind it (a test, a preview in the browser).
    console.warn('nothing the host tells will be heard', err);
  }
}
void hear();
