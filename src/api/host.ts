import { invoke } from '@tauri-apps/api/core';
import { installHost } from '@aperio/shared';

// The desktop's way to the host both apps share: one command for every call.
// Set up as the module loads, so whoever imports `client.ts` can ask.
installHost((name, argumentsJson) =>
  invoke<string>('host_call', { name, arguments: argumentsJson }),
);
