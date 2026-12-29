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
 *  `useDuplicateEvent.phone.test.tsx`). */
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
    copyZones: { question: { repeats: boolean; becameSeries: boolean }; verdicts: Record<string, unknown> } | null,
    after: { all_day: boolean; zone?: { tzid: string | null; end_tzid: string | null } },
    occurrences: { slotAllDay: boolean; kinds: Record<string, string> } | null,
    future?: {
      repeats: boolean;
      kinds: Record<string, string>;
      verdicts: Record<string, unknown>;
      rules: Record<string, string>;
      lost: Record<string, number>;
    } | null,
  ) => { nothingToCarry: boolean; targets: Target[] } | null;
  carryQuestion: (input: {
    plan: Plan;
    offer: unknown;
    scope: 'series' | 'occurrence' | 'future';
    zonesTo: { tzid: string | null; end_tzid: string | null } | null;
    ownClock?: boolean;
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
    const offer = carryOfferOf(plan, 'series', false, null, null, { all_day: false }, null);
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
    expect(carryOfferOf(plan, 'occurrence', true, verdicts, null, { all_day: false }, null)).toBeNull();
    const offer = carryOfferOf(plan, 'series', true, verdicts, null, { all_day: false }, null);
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
    expect(lines[0]).toContain('Bei einer Kopie liegen die Termine danach einen Tag später.');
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
    const offer = carryOfferOf(
      plan,
      'series',
      true,
      { [key(phone)]: { outcome: 'refused', reason: 'end_zone' } },
      null,
      { all_day: false },
      null,
    );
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

  // 3.9a: a single's zones, or times of day the changed event got, each
  // copy asked as its own editor takes them (E12, T10, K4, K12).
  it("names the copies that do not get a single's zones, and the zone a new event takes", async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const onDefault = copy('a');
    const series = copy('b');
    const refused = copy('c');
    const plan: Plan = {
      changed: ['title', 'start', 'end', 'all_day'],
      targets: [onDefault, series, refused],
      skipped: [],
      worth_carrying: true,
    };
    const copyZones = {
      question: { repeats: false, becameSeries: false },
      verdicts: {
        [key(onDefault)]: {
          outcome: 'onDefault',
          tzid: 'America/New_York',
          end_tzid: 'America/New_York',
          reason: 'zone_not_storable',
        },
        [key(series)]: { outcome: 'refused', reason: 'a_series' },
        [key(refused)]: { outcome: 'refused', reason: 'zone_not_storable' },
      },
    };
    // Only "Ganze Serie" asks the copies (a single's save is one).
    expect(carryOfferOf(plan, 'occurrence', false, null, copyZones, { all_day: false }, null)).toBeNull();
    const offer = carryOfferOf(plan, 'series', false, null, copyZones, { all_day: false }, null);
    const question = carryQuestion({
      plan,
      offer,
      scope: 'series',
      zonesTo: AUCKLAND,
      ownClock: true,
      calendarName,
      t: de,
    });
    const lines = question.message.split('\n');
    expect(lines[0]).toContain('3 Kopien bekommen die Zeitzone nicht.');
    expect(lines).toContain(
      'Die Kopie in Arbeit bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Auckland nicht speichern. Ihre Uhrzeiten stehen auf New York, wie bei einem neuen Termin dort.',
    );
    // Turning timed, a series keeps its times (K12), and says so.
    expect(lines).toContain(
      'Die Kopie in Familie bekommt die Zeitzone nicht: sie ist dort eine Serie. Ihre Zeiten bleiben.',
    );
    expect(lines).toContain(
      'Die Kopie in Verein bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Auckland nicht speichern. Ihre Zeiten bleiben.',
    );
  });

  it("names a copy of the other kind once, and a single's edge without a zone by the device's clock (K4, E10)", async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const single = copy('a');
    const series = copy('b');
    const plan: Plan = {
      changed: ['start_zone', 'end_zone', 'title'],
      targets: [single, series],
      skipped: [],
      worth_carrying: true,
    };
    const copyZones = {
      question: { repeats: false, becameSeries: false },
      verdicts: {
        [key(single)]: { outcome: 'changed', tzid: null, end_tzid: null },
        [key(series)]: { outcome: 'refused', reason: 'a_series' },
      },
    };
    const offer = carryOfferOf(plan, 'series', false, null, copyZones, { all_day: false }, null);
    const lines = carryQuestion({
      plan,
      offer,
      scope: 'series',
      zonesTo: { tzid: null, end_tzid: null },
      ownClock: true,
      calendarName,
      t: de,
    }).message.split('\n');
    expect(lines[0]).toBe(
      'Diese Verabredung liegt noch 2 weitere Male vor. Die Änderung (Zeitzone: keine eigene, Titel) mitziehen?',
    );
    expect(lines).toContain('Die Kopie in Familie ist dort eine Serie; die Zeitzone gilt für sie nicht.');
  });

  // Review round 2: the phone's offer measures with the changed event's
  // zones, so a single put on a new event's zone that is the event's own
  // clock is not named there either. That its callers hand them on, the
  // required parameter pins (mobile tsc).
  it("does not name a single whose new event's zone is the changed event's clock", async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const single = copy('a');
    const plan: Plan = { changed: ['start', 'end', 'all_day', 'title'], targets: [single], skipped: [], worth_carrying: true };
    const copyZones = {
      question: { repeats: true, becameSeries: false },
      verdicts: {
        [key(single)]: { outcome: 'onDefault', tzid: 'Asia/Calcutta', end_tzid: 'Asia/Calcutta', reason: 'not_a_series' },
      },
    };
    const said = (zone: { tzid: string | null; end_tzid: string | null }) => {
      const offer = carryOfferOf(plan, 'series', false, null, copyZones, { all_day: false, zone }, null);
      expect(offer?.targets).toEqual([single]);
      return carryQuestion({ plan, offer, scope: 'series', zonesTo: zone, calendarName, t: de }).message;
    };
    expect(said({ tzid: 'Asia/Kolkata', end_tzid: 'Asia/Kolkata' })).not.toContain('bekommt die Zeitzone nicht');
    expect(said(AUCKLAND)).toContain(
      'Die Kopie in Arbeit bekommt die Zeitzone nicht: sie ist dort keine Serie. Ihre Uhrzeiten stehen auf Kolkata, wie bei einem neuen Termin dort.',
    );
  });

  // 3.9b: "Nur diesen Termin" names a copy with no occurrence there once,
  // in the alert, and leaves it out of the ones it writes (K11).
  it('names a copy with no occurrence there in the alert, and only closes where none has one (K11)', async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const inPlace = copy('a');
    const none = copy('b');
    const plan: Plan = { changed: ['start', 'end'], targets: [inPlace, none], skipped: [], worth_carrying: true };
    const asked = (first: string, second: string) => ({
      slotAllDay: false,
      kinds: { [key(inPlace)]: first, [key(none)]: second },
      verdicts: {},
    });
    const offer = carryOfferOf(plan, 'occurrence', false, null, null, { all_day: false }, asked('in-place', 'no_occurrence'));
    expect(offer?.targets).toEqual([inPlace]);
    const question = carryQuestion({ plan, offer, scope: 'occurrence', zonesTo: null, calendarName, t: de });
    expect(question.nothingToCarry).toBe(false);
    const lines = question.message.split('\n');
    expect(lines[0]).toContain('Eine Kopie hat dort keinen Termin.');
    expect(lines).toContain('Die Kopie in Arbeit');
    expect(lines).not.toContain('Die Kopie in Familie');
    expect(lines).toContain('Die Kopie in Familie hat keinen Termin, der diesem entspricht; sie bleibt, wie sie ist.');
    const nothing = carryOfferOf(
      plan,
      'occurrence',
      false,
      null,
      null,
      { all_day: false },
      asked('no_occurrence', 'no_occurrence'),
    );
    const said = carryQuestion({ plan, offer: nothing, scope: 'occurrence', zonesTo: null, calendarName, t: de });
    expect(said.nothingToCarry).toBe(true);
    expect(said.message).toContain('Keine Kopie kann die Änderung bekommen.');
    expect(said.message).toContain('Die Kopie in Arbeit hat keinen Termin, der diesem entspricht');
    // Which occurrences it was about, as the desktop says it there too.
    expect(said.message.endsWith(de('dialogs.eventGroupCarry.scopeOccurrence'))).toBe(true);
  });

  // 3.9c: the zones of "Nur diesen Termin" travel; a copy whose calendar
  // keeps its occurrence on the series' zone is named with its reason, and
  // still gets the other changes (K5, E11).
  it('names the zones of "Nur diesen Termin", and a copy that does not get them, in the alert', async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const takes = copy('a');
    const keeps = copy('b');
    const LONDON = { tzid: 'Europe/London', end_tzid: 'Europe/London' };
    const plan: Plan = {
      changed: ['start_zone', 'end_zone', 'title'],
      targets: [takes, keeps],
      skipped: [],
      worth_carrying: true,
    };
    const offer = carryOfferOf(plan, 'occurrence', false, null, null, { all_day: false, zone: LONDON }, {
      slotAllDay: false,
      kinds: { [key(takes)]: 'in-place', [key(keeps)]: 'in-place' },
      verdicts: {
        [key(takes)]: { outcome: 'changed', ...LONDON },
        [key(keeps)]: { outcome: 'refused', reason: 'occurrence_zone' },
      },
    } as never);
    expect(offer?.targets).toEqual([takes, keeps]);
    const lines = carryQuestion({
      plan,
      offer,
      scope: 'occurrence',
      zonesTo: LONDON,
      ownClock: true,
      calendarName,
      t: de,
    }).message.split('\n');
    expect(lines[0]).toContain('Die Änderung (Zeitzone: London, Titel) mitziehen?');
    expect(lines[0]).toContain('Eine Kopie bekommt die Zeitzone nicht.');
    expect(lines).toContain('Die Kopie in Arbeit');
    expect(lines).toContain('Die Kopie in Familie');
    expect(lines).toContain(
      'Die Kopie in Familie bekommt die Zeitzone nicht: dieser Kalender hält einen Termin einer Serie auf der Zeitzone der Serie.',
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
    const offer = carryOfferOf(
      plan,
      'series',
      true,
      { [key(single)]: { outcome: 'refused', reason: 'not_a_series' } },
      null,
      { all_day: false },
      null,
    );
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

  // 3.9d: "Diesen und alle folgenden" cuts every copy with an occurrence
  // from the cut, and names a copy with none from there, or whose rule
  // cannot move, once, in the alert.
  it('names a copy with nothing from the cut, and one whose rule cannot move, in the alert', async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const cut = copy('a');
    const none = copy('b');
    const stuck = copy('c');
    const plan: Plan = {
      changed: ['start', 'end'],
      targets: [cut, none, stuck],
      skipped: [],
      worth_carrying: true,
    };
    const future = (first: string) => ({
      repeats: true,
      kinds: { [key(cut)]: first, [key(none)]: 'no_occurrence', [key(stuck)]: 'rule_cannot_move' },
      verdicts: { [key(cut)]: { outcome: 'unchanged' } },
      rules: { [key(stuck)]: 'ordinal_weekday' },
      lost: {},
    });
    const offer = carryOfferOf(plan, 'future', false, null, null, { all_day: false }, null, future('split'));
    expect(offer?.targets).toEqual([cut]);
    const question = carryQuestion({ plan, offer, scope: 'future', zonesTo: null, calendarName, t: de });
    expect(question.nothingToCarry).toBe(false);
    const lines = question.message.split('\n');
    expect(lines[0]).toContain('Eine Kopie hat ab dieser Stelle keinen Termin mehr.');
    expect(lines[0]).toContain('Bei einer Kopie kann die Wiederholung nicht mitwandern.');
    expect(lines[1]).toMatch(/^Betrifft dieses und alle folgenden Vorkommen\./);
    expect(lines).toContain('Die Kopie in Arbeit');
    expect(lines).not.toContain('Die Kopie in Familie');
    expect(lines).toContain(
      'Die Kopie in Familie hat ab dieser Stelle keinen Termin mehr; sie bleibt, wie sie ist.',
    );
    expect(lines).toContain(
      `Die Kopie in Verein bleibt, wie sie ist, denn ihre Wiederholung kann nicht mit dem neuen Datum oder der neuen Uhrzeit wandern: ${de(
        'dialogs.moveScope.refusal.ordinal_weekday',
      )}.`,
    );
    // Nothing left to cut: the alert only closes, and says why.
    const nothing = carryOfferOf(
      plan,
      'future',
      false,
      null,
      null,
      { all_day: false },
      null,
      future('no_occurrence'),
    );
    const said = carryQuestion({ plan, offer: nothing, scope: 'future', zonesTo: null, calendarName, t: de });
    expect(said.nothingToCarry).toBe(true);
    expect(said.message).toContain('Keine Kopie kann die Änderung bekommen.');
    expect(said.message).toContain('Die Kopie in Arbeit hat ab dieser Stelle keinen Termin mehr');
  });

  // 3.9d-2: a zone picked for the tail goes to each copy from its own cut
  // (K5, K8); the alert says the days, keeps the times of a series that does
  // not take the zone, and names a single once (K13).
  it('names the days, a series that keeps its times and a single without the zone after a zone picked for the tail', async () => {
    const { carryOfferOf, carryQuestion } = (await import(/* @vite-ignore */ CARRY)) as CarryModule;
    const moved = copy('a');
    const stays = copy('b');
    const single = copy('c');
    const plan: Plan = {
      changed: ['start_zone', 'end_zone'],
      targets: [moved, stays, single],
      skipped: [],
      worth_carrying: true,
    };
    const future = {
      repeats: true,
      kinds: { [key(moved)]: 'split', [key(stays)]: 'split', [key(single)]: 'single' },
      verdicts: {
        [key(moved)]: {
          outcome: 'changed',
          rrule: 'FREQ=WEEKLY;COUNT=8',
          start: '2026-11-15T15:00:00.000Z',
          end: '2026-11-15T16:00:00.000Z',
          exceptions: [],
          tzid: AUCKLAND.tzid,
          end_tzid: AUCKLAND.end_tzid,
          shiftMinutes: 0,
          zoneDays: 1,
        },
        [key(stays)]: { outcome: 'refused', reason: 'zone_not_storable' },
        [key(single)]: { outcome: 'refused', reason: 'not_a_series' },
      },
      rules: {},
      lost: {},
    };
    const after = { all_day: false, zone: AUCKLAND };
    const offer = carryOfferOf(plan, 'future', true, null, null, after, null, future);
    expect(offer?.targets).toEqual([moved, stays, single]);
    const lines = carryQuestion({ plan, offer, scope: 'future', zonesTo: AUCKLAND, calendarName, t: de }).message.split(
      '\n',
    );
    expect(lines[0]).toContain('Bei einer Kopie liegen die Termine danach einen Tag später.');
    // The single is named on its own line, not counted here (K4).
    expect(lines[0]).toContain('Eine Kopie bekommt die Zeitzone nicht.');
    expect(lines.find((line) => line.startsWith('Die Kopie in Familie bekommt die Zeitzone nicht:'))).toMatch(
      /Ihre Zeiten bleiben\.$/,
    );
    expect(lines).toContain('Die Kopie in Verein ist dort keine Serie; die Zeitzone gilt für sie nicht.');
    // The phone hands the pick on: without it, the same series would get the
    // other changes, its times among them.
    const unpicked = carryOfferOf(plan, 'future', false, null, null, after, null, future);
    const plain = carryQuestion({ plan, offer: unpicked, scope: 'future', zonesTo: AUCKLAND, calendarName, t: de });
    expect(plain.message).not.toContain('Ihre Zeiten bleiben');
  });
});
