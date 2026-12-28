// What the host tells by itself: somewhere, something is another now.
//
// A frontend hands over every event once, at its door (`hostTold`); whoever
// shows something of it listens for the kinds it needs. The kinds, and what
// each carries, are generated from `HostEvent` in the crate `aperio-host`.

import type { HostEvent } from './generated/HostEvent';

export type { HostEvent };

type Kind = HostEvent['kind'];

/** What an event of `K` carries; nothing where the kind says it all. */
type Of<K extends Kind> = Extract<HostEvent, { kind: K }> extends { of: infer Carried }
  ? Carried
  : undefined;

type Listener = (of: unknown) => void;

const listeners = new Map<Kind, Set<Listener>>();

/** Hear of `kind` from now on. Answers how to stop. */
export function onHostEvent<K extends Kind>(kind: K, listener: (of: Of<K>) => void): () => void {
  // Its own, so that the same function may listen twice.
  const heard: Listener = (of) => listener(of as Of<K>);
  const all = listeners.get(kind) ?? new Set<Listener>();
  listeners.set(kind, all.add(heard));
  return () => {
    all.delete(heard);
  };
}

/** The frontend's door: called with every event the host tells. */
export function hostTold(event: HostEvent): void {
  // A copy: whoever hears it may stop listening.
  for (const heard of [...(listeners.get(event.kind) ?? [])]) {
    try {
      heard('of' in event ? event.of : undefined);
    } catch (err) {
      // Not the others' fault.
      console.error('a listener failed over an event of the host', event.kind, err);
    }
  }
}
