import { invoke } from '@tauri-apps/api/core';
import { installHost } from '@aperio/shared';

import { waitingHost } from '../../testing/waiting';

// The door to the host in every test (`test-setup.ts`): a call reaches the
// `invoke` the test stands in with, under its own name and with its own
// arguments, beside the desktop's own commands. What it says of saves that wait
// is in short words of its own (`testing/waiting.ts`). What the host tells by
// itself a test says with `hostTold`.

/** What a test refuses with, as the host says it. */
function refusal(error: unknown): { code: string; message: string } {
  if (typeof error !== 'object' || error === null) {
    return { code: 'internal', message: String(error) };
  }
  const { code = 'internal', message = '' } = error as { code?: string; message?: string };
  return { code, message };
}

installHost(async (name, argumentsJson) => {
  const taken = JSON.parse(argumentsJson) as Record<string, unknown>;
  const waiting = waitingHost[name as keyof typeof waitingHost] as
    | ((taken: unknown) => unknown)
    | undefined;
  if (waiting) return JSON.stringify({ ok: waiting(taken) });
  try {
    const answer = await (Object.keys(taken).length > 0 ? invoke(name, taken) : invoke(name));
    return JSON.stringify({ ok: answer ?? null });
  } catch (error) {
    return JSON.stringify({ error: refusal(error) });
  }
});
