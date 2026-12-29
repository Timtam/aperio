// What the host says of saves and deletions that wait, for tests of who says it. The
// sentences themselves are tested where they are made (`host_core::waiting_words`).

import type { HostCalls } from '@aperio/shared';

import { words } from './removals';

type Saved = HostCalls['waiting_words']['arguments'];
type Shown = HostCalls['waiting_deletion_words']['arguments'];

export const waitingHost = {
  waiting_words: ({ saved, many }: Saved) => {
    const count = saved.filter((item) => item.pending != null).length;
    return words(many ? `${count} warten.` : 'Wartet.');
  },
  waiting_deletion_words: ({ shown }: Shown) => words(`„${shown.title}“ geht später.`),
};
