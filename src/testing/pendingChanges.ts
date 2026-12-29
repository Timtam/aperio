// The list of the pending changes as the host answers it, for tests of what a frontend
// makes of it. Its words are tested where they are made (`host_core::pending_words`).

import type { PendingAccountRow, PendingActions, PendingEntry, PendingList } from '@aperio/shared';

import { words } from './removals';

/** An entry that offers `more`, and nothing else. */
export const offers = (more: Partial<PendingActions> = {}): PendingActions => ({
  retry: false,
  keep_mine: null,
  keep_theirs: null,
  open: null,
  discard: null,
  remove: false,
  ...more,
});

/** A changed task that waits. */
export const anEntry = (over: Partial<PendingEntry> = {}): PendingEntry => ({
  id: 'change-1',
  title: words('Milch'),
  does: words('Aufgabe ändern'),
  summary: words('Aufgabe ändern, wartet'),
  state: 'waiting',
  standing: words('Der Anbieter ist ausgelastet.'),
  parts: [],
  cannot_keep: null,
  can: offers({
    retry: true,
    open: { of: 'task', id: 'task-1', list_id: 'list-1' },
    discard: words('Milch geht verloren.'),
  }),
  ...over,
});

/** One that arrived. */
export const landed = (over: Partial<PendingEntry> = {}): PendingEntry =>
  anEntry({ state: 'landed', standing: words('Angekommen.'), can: offers(), ...over });

export const google = (over: Partial<PendingAccountRow> = {}): PendingAccountRow => ({
  account_id: 'google',
  name: 'Google',
  paused: false,
  state: words('Ausgelastet.'),
  ...over,
});

/** The list with these entries, all of one account. */
export const listOf = (...entries: PendingEntry[]): PendingList => ({
  groups: entries.length > 0 ? [{ account_id: 'google', name: 'Google', entries }] : [],
  accounts: [google()],
  button: words(`Änderungen: ${entries.length}`),
  status: words(`${entries.length} Änderungen.`),
  needs_you: 0,
});
