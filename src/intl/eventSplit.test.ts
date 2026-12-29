import { describe, expect, it } from 'vitest';

import { carriedSplitDoubt } from '@aperio/shared';
import type { CalendarEvent, SeriesSplitOutcome } from '@aperio/shared';

import i18n from '../i18n';
import { Facts } from '../testing/coreErrors';

const en = i18n.getFixedT('en');
const tail = { id: 'tail', title: 'Planning' } as CalendarEvent;
const head = { id: 'head', title: 'Planning' } as CalendarEvent;
const lost = Facts.plain('network', 'timed out');
const refused = Facts.plain('conflict', 'changed on the server');

/** Both parts written, with what the provider said of them. */
const done = (of: { head?: Partial<CalendarEvent>; tail?: Partial<CalendarEvent> } = {}) =>
  ({
    cut: 'done',
    head: { ...head, ...of.head },
    tail: { ...tail, ...of.tail },
  }) as SeriesSplitOutcome;

describe('carriedSplitDoubt', () => {
  const doubt = (outcome: SeriesSplitOutcome) =>
    carriedSplitDoubt(
      outcome,
      { calendar: 'Work', cutoffIso: '2026-08-24T08:00:00.000Z', language: 'en' },
      en,
    );

  it('has none where both parts stand or nothing changed', () => {
    expect(doubt(done())).toBeNull();
    expect(doubt({ cut: 'taken_back', failure: refused })).toBeNull();
  });

  it('names the calendar and what is not certain there', () => {
    const leftover = Facts.createdMayStand('no-occurrence');
    const sentences = [
      doubt({ cut: 'unsure', tail, failure: lost }),
      doubt({ cut: 'twice', failure: refused }),
      doubt({ cut: 'tail_unsure', failure: leftover }),
      doubt({ cut: 'tail_unsure', failure: lost }),
    ];
    expect(sentences[0]).toContain('whether the old one now ends before it is unclear');
    expect(sentences[1]).toContain('nor its new part deleted again');
    expect(sentences[2]).toContain('could neither be completed nor deleted again');
    expect(sentences[3]).toContain('whether its new part was created is unclear');
    for (const sentence of sentences) expect(sentence).toMatch(/^In Work, .*24/);
  });
});
