// The one way from here to the host: the stores, the accounts and the sync
// behind the frontends.
//
// What a frontend asks for has a name and takes one object; both, and the
// answer, are generated from the tables in the crate `aperio-host`. How Rust is
// reached is the frontend's own, as for the rules (`core.ts`): it installs that
// one door at startup.

import type { HostAnswer } from './generated/HostAnswer';
import type { HostCalls } from './generated/HostCalls';

export type { HostCalls };

/** How a frontend reaches the host: the call `name` with its arguments as a
 *  JSON object in, a `HostAnswer` as JSON out. Rejects only where there is no
 *  host to ask. */
export type HostDoor = (name: string, argumentsJson: string) => Promise<string>;

let installed: HostDoor | null = null;

/** Bind the frontend's door. Answers the one before, for a test to put back. */
export function installHost(door: HostDoor | null): HostDoor | null {
  const before = installed;
  installed = door;
  return before;
}

/** What is only read: a caller's own readonly list may be handed over. */
type Read<T> = T extends object ? { readonly [Key in keyof T]: Read<T[Key]> } : T;

type Taken<Call extends keyof HostCalls> = Read<HostCalls[Call]['arguments']>;

/** What went wrong, for the shared readers (`errorMessage`, `writeErrorOf` and
 *  the others): its message and its `code`. */
function refusal({ code, message }: { code: string; message: string }): Error {
  return Object.assign(new Error(message), { code });
}

/** What a call answers; one that answers nothing says `null`. */
type Answer<Call extends keyof HostCalls> = [HostCalls[Call]['answer']] extends [null]
  ? void
  : HostCalls[Call]['answer'];

/** Ask the host for `name`. What may be left out is; rejects with an `Error`
 *  that has a `code`. */
export async function hostCall<Call extends keyof HostCalls>(
  name: Call,
  ...[taken]: Record<symbol, never> extends Taken<Call> ? [taken?: Taken<Call>] : [taken: Taken<Call>]
): Promise<Answer<Call>> {
  if (installed === null) {
    throw new Error('the host was asked before installHost(), which a frontend calls at startup');
  }
  const answer = JSON.parse(
    await installed(name, JSON.stringify(taken ?? {})),
  ) as HostAnswer<Answer<Call>>;
  if ('error' in answer) throw refusal(answer.error);
  return answer.ok;
}
