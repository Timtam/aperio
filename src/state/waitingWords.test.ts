import { describe, expect, it, vi } from 'vitest';

import { deletedOrWaiting, installHost, withWaiting } from '@aperio/shared';
import i18n from '../i18n';
import { hostThat } from '../testing/host';
import { aContact, anEvent, aTask } from '../testing/pendingChanges';
import { words } from '../testing/removals';

/** What an action says once a save of it waits: the sentence is the core's
 *  (`host_core::waiting_words`), and asked for only where something does wait. */

const t = i18n.getFixedT('de') as (key: string, values?: Record<string, unknown>) => string;
const SAID = '„Einkaufen“ auf heute verschoben.';

function host(answer: string) {
  const said = vi.fn((_taken: unknown) => (answer === '' ? [] : words(answer)));
  installHost(hostThat({ waiting_words: said, waiting_deletion_words: said }));
  return said;
}

describe('what an action says of its saves', () => {
  it('asks nothing where every save arrived', async () => {
    const said = host('Wartet.');
    expect(await withWaiting(SAID, [aTask(), null, undefined], t)).toBe(SAID);
    expect(await deletedOrWaiting('Gelöscht.', null, t)).toBe('Gelöscht.');
    expect(said).not.toHaveBeenCalled();
  });

  it('adds what the core says of those that wait, whatever they are', async () => {
    const said = host('Wartet.');
    const slot = 'event-1::rid::2026-12-24T08:30:00Z';
    const saved = [
      aTask({ pending: 'not_sent', was: 'local-1' }),
      aContact(),
      anEvent({ id: slot }),
    ];
    expect(await withWaiting(SAID, saved, t)).toBe(`${SAID} Wartet.`);
    expect(said.mock.calls).toEqual([
      [
        {
          many: true,
          saved: [
            expect.objectContaining({
              id: 'task-1',
              was: 'local-1',
              container_id: 'list-1',
              title: 'Milch kaufen',
              pending: 'not_sent',
              is_occurrence: false,
            }),
            expect.objectContaining({ container_id: 'book-1', title: 'Ada Lovelace' }),
            expect.objectContaining({ id: slot, is_occurrence: true }),
          ],
        },
      ],
    ]);
  });

  it('says one of several as such', async () => {
    const said = host('Wartet.');
    const one = [aTask({ pending: 'not_sent' })];
    await withWaiting(SAID, one, t);
    await withWaiting(SAID, one, t, { many: true });
    expect(said.mock.calls.map(([taken]) => (taken as { many: boolean }).many)).toEqual([
      false,
      true,
    ]);
  });

  it('adds nothing where the core has nothing to say of it', async () => {
    host('');
    expect(await withWaiting(SAID, [aTask({ pending: 'not_saved' })], t)).toBe(SAID);
  });

  it('says of a deletion that waits only what the core says', async () => {
    host('Geht später.');
    const shown = aTask({ pending: 'deleting' });
    expect(await deletedOrWaiting('„Einkaufen“ gelöscht.', shown, t)).toBe('Geht später.');
  });
});
