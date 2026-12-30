import { invoke } from '@tauri-apps/api/core';
import { installHost, type HostDoor } from '@aperio/shared';

import { settingsHost } from '../../testing/settingsHost';
import { waitingHost } from '../../testing/waiting';

// The door to the host in every test (`test-setup.ts`): a call reaches the
// `invoke` the test stands in with, under its own name and with its own
// arguments, beside the desktop's own commands. What it says of saves that wait
// is in short words of its own (`testing/waiting.ts`), and what is set for a
// calendar and what sections a list has stand in `testing/settingsHost.ts`. What the
// host tells by itself a test says with `hostTold`.

/** What a test refuses with, as the host says it. */
function refusal(error: unknown): { code: string; message: string } {
  if (typeof error !== 'object' || error === null) {
    return { code: 'internal', message: String(error) };
  }
  const { code = 'internal', message = '' } = error as { code?: string; message?: string };
  return { code, message };
}

/** What it answers by itself. */
const own = { ...waitingHost, ...settingsHost } as Record<string, (taken: unknown) => unknown>;

/** What a call answers that a test says nothing of, where that is not nothing. */
const none: Record<string, unknown> = {
  earlier_events: [],
  earlier_tasks: [],
  event_answers: { guests: null, yours: null },
};

export const door: HostDoor = async (name, argumentsJson) => {
  const taken = JSON.parse(argumentsJson) as Record<string, unknown>;
  const itself = own[name];
  try {
    if (itself) return JSON.stringify({ ok: itself(taken) ?? null });
    const answer = await (Object.keys(taken).length > 0 ? invoke(name, taken) : invoke(name));
    return JSON.stringify({ ok: answer ?? none[name] ?? null });
  } catch (error) {
    return JSON.stringify({ error: refusal(error) });
  }
};
installHost(door);
