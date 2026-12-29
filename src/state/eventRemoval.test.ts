import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  askAndRemoveEvent,
  installHost,
  onInvitationSendOffer,
  onSavedEventIdChange,
  type CalendarEvent,
  type Question,
} from '@aperio/shared';
import i18n from '../i18n';
import { Facts, phoneError } from '../testing/coreErrors';
import { hostThat } from '../testing/host';
import { anEvent } from '../testing/pendingChanges';
import { asks, refused, removed } from '../testing/removals';

/** A deletion between the core and a frontend (`shared/eventRemoval.ts`). */

const t = i18n.getFixedT('de') as (key: string, values?: Record<string, unknown>) => string;
const SLOT = '2026-12-14T09:00:00Z';
const OCCURRENCE = {
  ...anEvent(),
  series_id: 'event-1',
  occurrence_start: SLOT,
  recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
} as CalendarEvent;

/** The core answers with `steps`, one after the other. What it was asked for. */
function coreThat(...steps: unknown[]) {
  const remove = vi.fn((_taken: { removal: unknown }) => {
    const step = steps.shift();
    if (step instanceof Error) throw step;
    return step;
  });
  installHost(hostThat({ remove_event: remove }));
  return () => remove.mock.calls.map(([{ removal }]) => removal as Record<string, unknown>);
}
const answering = (...choices: (string | null)[]) =>
  vi.fn((_question: Question) => Promise.resolve(choices.shift() ?? null));

const stops: (() => void)[] = [];
afterEach(() => stops.splice(0).forEach((stop) => stop()));

describe('deleting an event', () => {
  it('starts it again with one answer more, until it is through', async () => {
    const taken = coreThat(
      asks('reach', 'Wie viel?', { occurrence: '!Diesen', series: '!Alle' }),
      asks('meeting', 'Auch das Meeting?', { keep: 'Behalten', delete: '!Löschen' }),
      removed('Weg.'),
    );
    const ask = answering('occurrence', 'keep');
    expect(await askAndRemoveEvent(OCCURRENCE, { ask, t, language: 'de' })).toEqual({
      removed: true,
      said: 'Weg.',
    });
    expect(ask.mock.calls.map(([question]) => question.id)).toEqual(['reach', 'meeting']);
    const removal = {
      event_id: 'event-1',
      calendar_id: OCCURRENCE.calendar_id,
      occurrence: expect.stringMatching(/^2026-12-14T09:00:00/) as string,
      language: 'de',
    };
    expect(taken()).toEqual([
      { ...removal, answers: {} },
      { ...removal, answers: { reach: 'occurrence' } },
      { ...removal, answers: { reach: 'occurrence', meeting: 'keep' } },
    ]);
  });

  it('says what was settled before', async () => {
    const taken = coreThat(removed('Weg.'));
    const ask = answering();
    const settled = { reach: 'series', tellsGuests: true } as const;
    await askAndRemoveEvent(OCCURRENCE, { ask, t, language: 'de', ...settled });
    expect(taken()).toEqual([expect.objectContaining({ reach: 'series', tells_guests: true })]);
  });

  it('is called off by a question without an answer', async () => {
    const taken = coreThat(asks('sure', 'Löschen?', { yes: '!Löschen' }));
    const ask = answering(null);
    expect(await askAndRemoveEvent(anEvent(), { ask, t, language: 'de' })).toBeNull();
    expect(taken()).toHaveLength(1);
  });

  it('says why it did not go', async () => {
    coreThat(refused('Nur lesbar.'), phoneError(Facts.unreached('offline')));
    const remove = () => askAndRemoveEvent(anEvent(), { ask: answering(), t, language: 'de' });
    expect(await remove()).toEqual({ removed: false, said: 'Nur lesbar.' });
    const broken = await remove();
    expect(broken?.removed).toBe(false);
    expect(broken?.said).toMatch(/Anbieter nicht erreicht/);
    expect(broken?.said).not.toMatch(/unreached|\{/);
  });

  it('tells whoever holds the series the id it has now', async () => {
    coreThat(removed('Gekürzt.', { series_id: 'event-1+' }), removed('Weg.'));
    const heard = vi.fn();
    stops.push(onSavedEventIdChange(heard));
    const remove = () => askAndRemoveEvent(OCCURRENCE, { ask: answering(), t, language: 'de' });
    await remove();
    expect(heard.mock.calls).toEqual([
      [expect.objectContaining({ from: 'event-1', to: 'event-1+' })],
    ]);
    await remove();
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it('offers the mail to the guests once the caller is through', async () => {
    const offer = { event: anEvent(), offer: 'cancel' as const };
    coreThat(removed('Weg.', { to_send: offer }));
    const offered: unknown[] = [];
    stops.push(onInvitationSendOffer((one) => offered.push(one)));
    await askAndRemoveEvent(anEvent(), { ask: answering(), t, language: 'de' });
    expect(offered).toEqual([]);
    await vi.waitFor(() => expect(offered).toEqual([offer]));
  });
});
