// Who you are in the task lists of your accounts, as the host knows it
// (`host_core::reads::ReadHost::own_people`): one copy for everybody who tells your tasks
// from the others'. An account that never said it is asked behind the answer.

import { hostCall } from './hostCall';
import { onHostEvent } from './hostEvents';
import { kept } from './kept';

/** You, by the id of the list, under the one key there is. */
export const ownPeople = kept((_: string) => hostCall('own_people'), {
  follow: (again) =>
    onHostEvent('cache_updated', ({ scope }) => {
      if (scope === 'tasks' || scope === 'task_lists') again();
    }),
});
