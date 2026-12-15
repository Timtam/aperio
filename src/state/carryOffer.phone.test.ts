import { describe, expect, it } from 'vitest';

import i18n from '../i18n';

/**
 * The carry question on the phone is one native alert, asked by the editor
 * before the carry screen opens (Toni, 2026-11-30: the question native, the
 * screen only for the report). Its message has to say all the screen said
 * before the user decides: the question, which occurrences it is about, the
 * copies it writes, the copies it may not write, and why a copy does not get
 * the zone. The phone has no test runner of its own, so its module runs here.
 */

/** The phone's module, through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const CARRY = '../../mobile/src/state/carryOffer';

type Target = { calendar_id: string; event_id: string; title: string; writable: boolean };
type Plan = { changed: string[]; targets: Target[]; skipped: Target[]; worth_carrying: boolean };
type Translate = (key: string, values?: Record<string, unknown>) => string;
type CarryModule = {
  carryOfferOf: (
    plan: Plan,
    scope: 'series' | 'occurrence' | 'future',
    zoneMoved: boolean,
    zoneVerdicts: Record<string, unknown> | null,
  ) => { nothingToCarry: boolean; targets: Target[] } | null;
  carryQuestion: (input: {
    plan: Plan;
    offer: unknown;
    scope: 'series' | 'occurrence' | 'future';
    zonesTo: { tzid: string | null; end_tzid: string | null } | null;
    calendarName: (id: string) => string;
    t: Translate;
  }) => { nothingToCarry: boolean; message: string };
};

const de = i18n.getFixedT('de') as unknown as Translate;
const NAMES: Record<string, string> = { a: 'Arbeit', b: 'Familie', c: 'Verein', r: 'Feiertage' };
const calendarName = (id: string) => NAMES[id] ?? id;
const copy = (calendar_id: string, writable = true): Target => ({
  calendar_id,
  event_id: `ev-${calendar_id}`,
  title: 'Teamrunde',
  writable,
});
/** A series moved onto Auckland at both edges. */
const AUCKLAND = { tzid: 'Pacific/Auckland', end_tzid: 'Pacific/Auckland' };
/** The verdicts are keyed as `carryTargetKey` keys them. */
const key = (target: Target) => JSON.stringify([target.calendar_id, target.event_id]);

describe('the carry question as one native alert', () => {
  it('names the copies it writes and the ones it may not, one per line', async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const plan: Plan = {
      changed: ['title'],
      targets: [copy('a'), copy('b')],
      skipped: [copy('r', false)],
      worth_carrying: true,
    };
    const offer = carryOfferOf(plan, 'series', false, null);
    expect(offer).toBeNull();
    const question = carryQuestion({ plan, offer, scope: 'series', zonesTo: null, calendarName, t: de });
    expect(question.nothingToCarry).toBe(false);
    expect(question.message.split('\n')).toEqual([
      'Diese Verabredung liegt noch 2 weitere Male vor. Die Änderung (Titel) mitziehen?',
      'Die Kopie in Arbeit',
      'Die Kopie in Familie',
      'Die Kopie in Feiertage kann nicht geändert werden — dieser Kalender ist nur lesbar.',
    ]);
  });

  it('says which occurrences it is about, past the series', async () => {
    const { carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const plan: Plan = { changed: ['location'], targets: [copy('a')], skipped: [], worth_carrying: true };
    const lines = (scope: 'occurrence' | 'future') =>
      carryQuestion({ plan, offer: null, scope, zonesTo: null, calendarName, t: de }).message.split('\n');
    expect(lines('occurrence')[1]).toBe('Betrifft nur dieses eine Vorkommen.');
    expect(lines('future')[1]).toMatch(/^Betrifft dieses und alle folgenden Vorkommen\./);
  });

  it("after a zone change, names how far the copies move and why the others don't get the zone", async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const moved = copy('a');
    const refused = copy('b');
    const single = copy('c');
    const plan: Plan = {
      changed: ['start_zone', 'end_zone'],
      targets: [moved, refused, single],
      skipped: [],
      worth_carrying: true,
    };
    const verdicts = {
      [key(moved)]: {
        outcome: 'changed',
        rrule: 'FREQ=WEEKLY',
        start: '2026-12-15T09:00:00Z',
        end: '2026-12-15T10:00:00Z',
        exceptions: [],
        tzid: 'Pacific/Auckland',
        end_tzid: 'Pacific/Auckland',
        shiftMinutes: 0,
        zoneDays: 1,
      },
      [key(refused)]: { outcome: 'refused', reason: 'zone_not_storable' },
      [key(single)]: { outcome: 'refused', reason: 'not_a_series' },
    };
    // Only a series' save offers the zone.
    expect(carryOfferOf(plan, 'occurrence', true, verdicts)).toBeNull();
    const offer = carryOfferOf(plan, 'series', true, verdicts);
    const question = carryQuestion({
      plan,
      offer,
      scope: 'series',
      zonesTo: AUCKLAND,
      calendarName,
      t: de,
    });
    expect(question.nothingToCarry).toBe(false);
    const lines = question.message.split('\n');
    // The question, the day it moves and the count of copies left out make
    // one paragraph, as on the screen.
    expect(lines[0]).toContain('Die Änderung (Zeitzone: Auckland) mitziehen?');
    expect(lines[0]).toContain('Bei einer Kopie rücken die Termine dabei einen Tag zurück.');
    expect(lines[0]).toContain('Eine Kopie bekommt die Zeitzone nicht.');
    // The copies it goes to: the refused series stays one, the single event
    // with no text changed does not.
    expect(lines).toContain('Die Kopie in Arbeit');
    expect(lines).toContain('Die Kopie in Familie');
    expect(lines).not.toContain('Die Kopie in Verein');
    expect(lines).toContain(
      'Die Kopie in Familie bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Auckland nicht speichern. Ihre Zeiten bleiben.',
    );
    expect(lines).toContain(
      'Die Kopie in Verein ist dort keine Serie; die Zeitzone gilt für sie nicht.',
    );
  });

  it("names each edge's zone and why a copy cannot keep two clocks (E7, T4)", async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const phone = copy('a');
    const plan: Plan = {
      changed: ['start_zone', 'end_zone', 'title'],
      targets: [phone],
      skipped: [],
      worth_carrying: true,
    };
    const offer = carryOfferOf(plan, 'series', true, {
      [key(phone)]: { outcome: 'refused', reason: 'end_zone' },
    });
    const question = carryQuestion({
      plan,
      offer,
      scope: 'series',
      zonesTo: { tzid: 'Europe/Berlin', end_tzid: 'Europe/London' },
      calendarName,
      t: de,
    });
    const lines = question.message.split('\n');
    expect(lines[0]).toContain(
      'Die Änderung (Zeitzone Beginn: Berlin, Zeitzone Ende: London, Titel) mitziehen?',
    );
    expect(lines).toContain(
      'Die Kopie in Arbeit bekommt die Zeitzone nicht: dieser Kalender behält für das Ende keine eigene Zeitzone. Ihre Zeiten bleiben.',
    );
  });

  it('only says so when no copy can take the change: nothing to ask', async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const single = copy('c');
    const plan: Plan = {
      changed: ['start_zone', 'end_zone'],
      targets: [single],
      skipped: [copy('r', false)],
      worth_carrying: true,
    };
    const offer = carryOfferOf(plan, 'series', true, {
      [key(single)]: { outcome: 'refused', reason: 'not_a_series' },
    });
    const question = carryQuestion({
      plan,
      offer,
      scope: 'series',
      zonesTo: AUCKLAND,
      calendarName,
      t: de,
    });
    expect(question.nothingToCarry).toBe(true);
    expect(question.message).toBe(
      [
        'Keine Kopie kann die Änderung bekommen.',
        'Die Kopie in Verein ist dort keine Serie; die Zeitzone gilt für sie nicht.',
        'Die Kopie in Feiertage kann nicht geändert werden — dieser Kalender ist nur lesbar.',
      ].join(' '),
    );
  });
});
