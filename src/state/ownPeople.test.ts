import { expect, it, vi } from 'vitest';

import { hostTold, installHost, ownPeople } from '@aperio/shared';

import { hostThat } from '@aperio/shared/testing/host';

/** Who you are in your lists, as a view shows it. Who that is comes from the host. */

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

it('is taken up while the view is open, once the account has said it', async () => {
  const me = { id: '7', name: 'Toni', email: null };
  const own_people = vi.fn().mockReturnValueOnce({}).mockReturnValue({ L1: me });
  installHost(hostThat({ own_people }));
  const draws = vi.fn();
  const stop = ownPeople.watch(['all'], draws);
  await settled();
  expect(ownPeople.look('all').value).toEqual({});

  const told = (scope: 'events' | 'tasks') =>
    hostTold({ kind: 'cache_updated', of: { scope, account_id: 'acc', container_id: 'L1' } });
  told('events');
  await settled();
  expect(own_people).toHaveBeenCalledTimes(1);
  told('tasks');
  await settled();
  expect(ownPeople.look('all').value).toEqual({ L1: me });
  expect(draws).toHaveBeenCalledTimes(2);
  stop();
});
