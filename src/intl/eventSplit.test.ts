import { describe, expect, it } from 'vitest';

import { carriedSplitDoubt, splitSaid } from '@aperio/shared';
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

/** What an editor says of the outcome of splitting "Planning" at 24 August. */
const said = (outcome: SeriesSplitOutcome, invited = false) =>
  splitSaid(
    outcome,
    { title: 'Planning', cutoffIso: '2026-08-24T08:00:00.000Z', invited, language: 'en' },
    en,
  );

describe('splitSaid', () => {
  it('has nothing to say where both parts are written', () => {
    expect(said(done())).toEqual({ kind: 'written', tail, saved: tail, notice: null });
  });

  it('names the part that waits, the new one first', () => {
    const pending = 'not_sent' as const;
    expect(said(done({ head: { pending } }))).toMatchObject({ saved: { id: 'head', pending } });
    const both = done({ head: { pending }, tail: { pending } });
    expect(said(both)).toMatchObject({ saved: { id: 'tail', pending } });
  });

  it('names what the provider brought back with the cut, and a missed last look (253)', () => {
    const kept = said(done({ head: { deletions_not_restored: ['2026-08-10T08:00:00Z'] } }));
    expect(kept.kind).toBe('written');
    const { notice } = kept as { notice: string };
    expect(notice).toContain('August 10');
    const last_look_error = Facts.plain('network', 'timed out');
    const both = said(
      done({ head: { deletions_not_restored: ['2026-08-10T08:00:00Z'] }, tail: { last_look_error } }),
    );
    // One text: of two announcements at once only the last is heard.
    expect((both as { notice: string }).notice.startsWith(`${notice} `)).toBe(true);
  });

  it('keeps the new part where the cut may have arrived, and says so (144, 145)', () => {
    const outcome: SeriesSplitOutcome = { cut: 'unsure', tail, failure: lost };
    const unsure = said(outcome);
    expect(unsure).toMatchObject({ kind: 'written', tail });
    const { notice } = unsure as { notice: string };
    expect(notice).toContain('whether the old series now ends before it is unclear');
    expect(notice).toContain('it may show twice');
  });

  it('closes on a new part that could neither be completed nor deleted (203, 210)', () => {
    for (const invited of [false, true]) {
      const failure = Facts.createdMayStand('no-occurrence', { invited });
      const stands = said({ cut: 'tail_unsure', failure }, true);
      expect(stands.kind).toBe('close');
      const { notice } = stands as { notice: string };
      expect(notice).toContain('could neither be completed nor deleted again');
      // Whether its invitation went out is the provider's word, not the editor's.
      expect(notice.includes('may have received an invitation')).toBe(invited);
    }
  });

  it('hands a lost answer to the new part on as any failed save', () => {
    const outcome: SeriesSplitOutcome = { cut: 'tail_unsure', failure: lost };
    expect(said(outcome)).toEqual({ kind: 'failed', failure: lost, sentence: null });
  });

  it('closes where neither the cut nor the deletion of the new part went through', () => {
    const quiet = said({ cut: 'twice', failure: refused });
    expect(quiet.kind).toBe('close');
    const { notice } = quiet as { notice: string };
    expect(notice).toContain('the new one could not be deleted again');
    expect(notice).not.toContain('invitation');
    const mailed = said({ cut: 'twice', failure: refused }, true);
    expect((mailed as { notice: string }).notice).toContain('may have received an invitation');
  });

  it('leaves the editor open once the new part is gone again, and names its mail (212)', () => {
    const outcome: SeriesSplitOutcome = { cut: 'taken_back', failure: refused };
    expect(said(outcome)).toEqual({ kind: 'failed', failure: refused, sentence: null });
    const mailed = said(outcome, true);
    expect(mailed).toMatchObject({ kind: 'failed', failure: refused });
    expect((mailed as { sentence: string }).sentence).toContain('also received its cancellation');
  });
});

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
