import { invoke } from '@tauri-apps/api/core';
import { installHost } from '@aperio/shared';

// The door to the host in every test (`test-setup.ts`): a call reaches the
// `invoke` the test stands in with, under its own name and with its own
// arguments, beside the desktop's own commands. What the host tells by itself a
// test says with `hostTold`.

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
  try {
    const answer = await (Object.keys(taken).length > 0 ? invoke(name, taken) : invoke(name));
    return JSON.stringify({ ok: answer ?? null });
  } catch (error) {
    return JSON.stringify({ error: refusal(error) });
  }
});
