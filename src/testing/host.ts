// A host for tests of what a frontend asks it (`hostCall`).

import type { HostCalls, HostDoor } from '@aperio/shared';

type Answers = { [Call in keyof HostCalls]?: (taken: HostCalls[Call]['arguments']) => unknown };

/** The door to a host that knows `answers`, by the names of its calls. What one
 *  of them throws is in the answer, as the host says it. */
export function hostThat(answers: Answers): HostDoor {
  return async (name, argumentsJson) => {
    const answer = answers[name as keyof HostCalls] as ((taken: unknown) => unknown) | undefined;
    if (!answer) throw new Error(`nobody told this host what to answer to ${name}`);
    try {
      return JSON.stringify({ ok: (await answer(JSON.parse(argumentsJson))) ?? null });
    } catch (error) {
      const { code = 'internal', message } = error as { code?: string; message: string };
      return JSON.stringify({ error: { code, message } });
    }
  };
}
