import { describe, expect, it, vi } from 'vitest';

import { installHost, withWaiting } from '@aperio/shared';
import i18n from '../i18n';
import { hostThat } from '../testing/host';
import { anEvent } from '../testing/items';
import { words } from '../testing/removals';

/** What an action says once a save of it waits: the sentence is the core's
 *  (`host_core::waiting_words`), and asked for only where something does wait. */

const t = i18n.getFixedT('de') as (key: string, values?: Record<string, unknown>) => string;
const SAID = '„Einkaufen“ auf heute verschoben.';

function host(answer: string) {
  const said = vi.fn((_taken: unknown) => (answer === '' ? [] : words(answer)));
  installHost(hostThat({ waiting_words: said }));
  return said;
}

describe('what an action says of its saves', () => {
  it('asks nothing where every save arrived', async () => {
    const said = host('Wartet.');
    expect(await withWaiting(SAID, [anEvent(), null, undefined], t)).toBe(SAID);
    expect(said).not.toHaveBeenCalled();
  });

  it('adds what the core says of those that wait', async () => {
    const said = host('Wartet.');
    const slot = 'event-1::rid::2026-12-24T08:30:00Z';
    const saved = [anEvent({ pending: 'not_sent', was: 'local-1' }), anEvent({ id: slot })];
    expect(await withWaiting(SAID, saved, t)).toBe(`${SAID} Wartet.`);
    expect(said.mock.calls).toEqual([
      [
        {
          many: true,
          saved: [
            {
              id: anEvent().id,
              was: 'local-1',
              container_id: anEvent().calendar_id,
              title: anEvent().title,
              pending: 'not_sent',
              is_occurrence: false,
            },
            expect.objectContaining({ id: slot, is_occurrence: true }),
          ],
        },
      ],
    ]);
  });

  it('adds nothing where the core has nothing to say of it', async () => {
    host('');
    expect(await withWaiting(SAID, [anEvent({ pending: 'not_saved' })], t)).toBe(SAID);
  });
});
