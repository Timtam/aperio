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
import { Facts, phoneError } from '@aperio/shared/testing/coreErrors';
import { hostThat } from '@aperio/shared/testing/host';
import { offered } from '@aperio/shared/testing/invitationSend';
import { anEvent } from '@aperio/shared/testing/items';
import { asks, READY, refused, removed } from '@aperio/shared/testing/removals';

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
const answering = (...choices: (string | null)[]) => ({
  ask: vi.fn((_question: Question) => Promise.resolve(choices.shift() ?? null)),
  done: vi.fn(),
});

const stops: (() => void)[] = [];
afterEach(() => stops.splice(0).forEach((stop) => stop()));

describe('deleting an event', () => {
  it('starts it again with one answer more, until it is through', async () => {
    const taken = coreThat(
      asks('reach', 'Wie viel?', { occurrence: '!Diesen', series: '!Alle' }),
      asks('meeting', 'Auch das Meeting?', { keep: 'Behalten', delete: '!Löschen' }),
      READY,
      removed('Weg.'),
    );
    const asker = answering('occurrence', 'keep');
    expect(await askAndRemoveEvent(OCCURRENCE, { asker, t, language: 'de' })).toEqual({
      removed: true,
      said: 'Weg.',
    });
    expect(asker.ask.mock.calls.map(([question]) => question.id)).toEqual(['reach', 'meeting']);
    const removal = {
      event_id: 'event-1',
      calendar_id: OCCURRENCE.calendar_id,
      title: OCCURRENCE.title,
      occurrence: expect.stringMatching(/^2026-12-14T09:00:00/) as string,
      language: 'de',
    };
    const answers = { reach: 'occurrence', meeting: 'keep' };
    expect(taken()).toEqual([
      { ...removal, answers: {}, go: false },
      { ...removal, answers: { reach: 'occurrence' }, go: false },
      { ...removal, answers, go: false },
      { ...removal, answers, go: true },
    ]);
  });

  it('puts the last question away before it goes ahead', async () => {
    const asker = answering('yes');
    const order: string[] = [];
    asker.done.mockImplementation(() => void order.push('away'));
    const steps = [asks('sure', 'Löschen?', { yes: '!Löschen' }), READY, removed('Weg.')];
    installHost(
      hostThat({
        remove_event: ({ removal }: { removal: { go?: boolean } }) => {
          order.push(removal.go ? 'delete' : 'ask');
          return steps.shift();
        },
      }),
    );
    await askAndRemoveEvent(anEvent(), { asker, t, language: 'de' });
    expect(order.slice(0, 4)).toEqual(['ask', 'ask', 'away', 'delete']);
  });

  it('says what was settled before', async () => {
    const taken = coreThat(removed('Weg.'));
    const asker = answering();
    const settled = { reach: 'series', tellsGuests: true } as const;
    await askAndRemoveEvent(OCCURRENCE, { asker, t, language: 'de', ...settled });
    expect(taken()).toEqual([expect.objectContaining({ reach: 'series', tells_guests: true })]);
  });

  it('is called off by a question without an answer', async () => {
    const taken = coreThat(asks('sure', 'Löschen?', { yes: '!Löschen' }));
    const asker = answering(null);
    expect(await askAndRemoveEvent(anEvent(), { asker, t, language: 'de' })).toBeNull();
    expect(taken()).toHaveLength(1);
    expect(asker.done).toHaveBeenCalled();
  });

  it('says why it did not go', async () => {
    coreThat(refused('Nur lesbar.'), phoneError(Facts.unreached('offline')));
    const remove = () => askAndRemoveEvent(anEvent(), { asker: answering(), t, language: 'de' });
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
    const remove = () => askAndRemoveEvent(OCCURRENCE, { asker: answering(), t, language: 'de' });
    await remove();
    expect(heard.mock.calls).toEqual([
      [expect.objectContaining({ from: 'event-1', to: 'event-1+' })],
    ]);
    await remove();
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it('offers the mail to the guests once the caller is through', async () => {
    const offers = [offered('Den Gästen absagen?', { offer: 'cancel' })];
    coreThat(removed('Weg.', { to_send: offers }));
    const heard: unknown[] = [];
    stops.push(onInvitationSendOffer((some) => heard.push(some)));
    await askAndRemoveEvent(anEvent(), { asker: answering(), t, language: 'de' });
    expect(heard).toEqual([]);
    await vi.waitFor(() => expect(heard).toEqual([offers]));
  });
});
