import { describe, expect, it } from 'vitest';

import i18n from '../i18n';
import {
  asksCopyZones,
  carriedZoneOf,
  carryOfferFor,
  carryOfferText,
  carryTargetKey,
  copyZonesBeforeOffer,
  copyZonesCarry,
  copyZonesOffer,
  copyZonesReport,
  copyZonesVerdict,
  deviceZoneFacts,
  zonesAroundSave,
  type CarryableFields,
  type CarryField,
  type CarryPlan,
  type CarryTarget,
  type CopyZones,
  type CopyZonesQuestion,
} from '@aperio/shared';

/**
 * A whole copy's zones where no series' start zone moved (DESIGN-event-
 * time-zone.md, stage 3, step 3.9a: E12, E7, T10, K4, K12): each copy is
 * asked as its own editor would take a pick of the changed event's zones
 * (`zonesOntoCopy`, the real WebAssembly door), the offer leaves out the
 * copies already on them and names the ones that do not get them, and the
 * carry writes the zones with the other changes, or the other changes
 * alone.
 */

const de = i18n.getFixedT('de') as unknown as (key: string, values?: Record<string, unknown>) => string;
const NAMES: Record<string, string> = { a: 'Arbeit', b: 'Familie', c: 'Verein', x: 'Exchange' };
const calendarName = (id: string) => NAMES[id] ?? id;

const target = (calendar_id: string, writable = true): CarryTarget => ({
  calendar_id,
  event_id: `ev-${calendar_id}`,
  title: 'Teamrunde',
  writable,
});
const plan = (changed: CarryField[], targets: CarryTarget[], skipped: CarryTarget[] = []): CarryPlan => ({
  changed,
  targets,
  skipped,
  worth_carrying: true,
});
const verdicts = (pairs: [CarryTarget, CopyZones][]) =>
  new Map(pairs.map(([copy, verdict]) => [carryTargetKey(copy), verdict]));

const BERLIN = 'Europe/Berlin';
const NEW_YORK = 'America/New_York';
const zones = (tzid: string | null, end_tzid: string | null = tzid) => ({ tzid, end_tzid });

/** The changed event after its save: a single, timed, on `zone`. */
const after = (zone: { tzid: string | null; end_tzid: string | null } | undefined, over: Partial<CarryableFields> = {}): CarryableFields => ({
  title: 'Teamrunde',
  start: '2026-12-20T09:00:00Z',
  end: '2026-12-20T10:00:00Z',
  all_day: false,
  location: null,
  description: null,
  zone,
  ...over,
});

/** A copy as read: a timed single on `tzid`, unless `over` says otherwise. */
const copy = (tzid: string | null, over: Record<string, unknown> = {}) => ({
  start: '2026-12-20T09:00:00Z',
  end: '2026-12-20T10:00:00Z',
  all_day: false,
  recurrence: null as { rrule: string } | null,
  tzid,
  end_tzid: tzid,
  ...over,
});
const allDay = (over: Record<string, unknown> = {}) =>
  copy(null, { start: '2026-12-20T00:00:00Z', end: '2026-12-21T00:00:00Z', all_day: true, ...over });
const WEEKLY = { rrule: 'FREQ=WEEKLY;BYDAY=SU' };

const SINGLE: CopyZonesQuestion = { repeats: false, becameSeries: false };
const SERIES: CopyZonesQuestion = { repeats: true, becameSeries: false };
const BECAME_SERIES: CopyZonesQuestion = { repeats: true, becameSeries: true };
const ZONES: CarryField[] = ['start_zone', 'end_zone'];
const TIMED: CarryField[] = ['start', 'end', 'all_day'];
/** A device in New York: a new event in a calendar that stores it gets it. */
const DEVICE = deviceZoneFacts(NEW_YORK, []);
/** A calendar that stores New York only, as an Exchange server may. */
const NEW_YORK_ONLY = { time_zones: [NEW_YORK] };

describe('the zones a carry carries (carriedZoneOf)', () => {
  it('names both edges as stored, an end without a zone as a clock of its own', () => {
    expect(carriedZoneOf({ all_day: false, tzid: BERLIN, end_tzid: BERLIN })).toEqual(zones(BERLIN));
    expect(carriedZoneOf({ all_day: false, tzid: BERLIN, end_tzid: NEW_YORK })).toEqual(zones(BERLIN, NEW_YORK));
    // Review round 1: the device's clock for a single, UTC for a series,
    // not the start's zone.
    expect(carriedZoneOf({ all_day: false, tzid: BERLIN, end_tzid: null })).toEqual(zones(BERLIN, null));
    expect(carriedZoneOf({ all_day: false })).toEqual(zones(null));
  });

  it('carries none for an all-day event, or where its calendar stores no zones (K7)', () => {
    expect(carriedZoneOf({ all_day: true, tzid: BERLIN })).toBeUndefined();
    expect(carriedZoneOf({ all_day: false, tzid: null }, { time_zones: 'none' })).toBeUndefined();
    expect(carriedZoneOf({ all_day: false, tzid: BERLIN, end_tzid: BERLIN }, { time_zones: [BERLIN] })).toEqual(
      zones(BERLIN),
    );
  });
});

describe('the zones a save gave as the carry measures them (zonesAroundSave)', () => {
  type Zones = ReturnType<typeof zones>;
  const measured = (before: Zones, saved: Zones, becameSeries = true, defaultZone: string | null = BERLIN) =>
    zonesAroundSave({ before, after: saved, becameSeries, deviceZone: BERLIN, defaultZone });
  const as = (before: Zones | undefined, after: Zones | undefined) => ({ before, after });

  it("measures an edge the save gave the device's zone as it stood (H2)", () => {
    expect(measured(zones(null), zones(BERLIN))).toEqual(as(zones(null), zones(null)));
    // One zone under two names is one clock, however the save spells it.
    expect(
      zonesAroundSave({ before: zones(null), after: zones('Asia/Calcutta'), becameSeries: true, deviceZone: 'Asia/Kolkata', defaultZone: 'Asia/Kolkata' }),
    ).toEqual(as(zones(null), zones(null)));
    // Only the edge without a zone took the default.
    expect(measured(zones(NEW_YORK, null), zones(NEW_YORK, BERLIN))).toEqual(
      as(zones(NEW_YORK, null), zones(NEW_YORK, null)),
    );
  });

  // Review round 2: the core reads a UTC name and a name tzdata does not
  // know as no zone too (`named_clock`), so the default is no change there.
  it('measures an edge whose name names no clock as it stood, like one without a name', () => {
    expect(measured(zones('UTC'), zones(BERLIN))).toEqual(as(zones('UTC'), zones('UTC')));
    expect(measured(zones('Customized Time Zone'), zones(BERLIN))).toEqual(
      as(zones('Customized Time Zone'), zones('Customized Time Zone')),
    );
    expect(measured(zones(NEW_YORK, 'Etc/UTC'), zones(NEW_YORK, BERLIN))).toEqual(
      as(zones(NEW_YORK, 'Etc/UTC'), zones(NEW_YORK, 'Etc/UTC')),
    );
  });

  // Review round 3: the edge stood on the device's clock (E10), so another
  // clock picked as it became a series, UTC's among them, is a change, said
  // from the device's zone by its name.
  it("measures another clock picked there from the device's, UTC's among them", () => {
    expect(measured(zones(null), zones(NEW_YORK))).toEqual(as(zones(BERLIN), zones(NEW_YORK)));
    expect(measured(zones('UTC'), zones(NEW_YORK))).toEqual(as(zones(BERLIN), zones(NEW_YORK)));
    expect(measured(zones(null), zones(null))).toEqual(as(zones(BERLIN), zones(null)));
    expect(measured(zones('Customized Time Zone'), zones('UTC'))).toEqual(as(zones(BERLIN), zones('UTC')));
    // Only the edge that moved.
    expect(measured(zones(null), zones(BERLIN, null))).toEqual(as(zones(null, BERLIN), zones(null, null)));
  });

  // Review round 4: where its calendar cannot store the device's zone (22a)
  // or its zones are only read (H4), the save gives such an edge none: that
  // is no change either, but a clock picked there still is.
  it('measures the none a save gave where the device\'s zone does not go as it stood', () => {
    expect(measured(zones(null), zones(null), true, null)).toEqual(as(zones(null), zones(null)));
    expect(measured(zones('UTC'), zones('UTC'), true, null)).toEqual(as(zones('UTC'), zones('UTC')));
    expect(measured(zones(NEW_YORK, null), zones(NEW_YORK, null), true, null)).toEqual(
      as(zones(NEW_YORK, null), zones(NEW_YORK, null)),
    );
    expect(measured(zones(null), zones(NEW_YORK), true, null)).toEqual(as(zones(BERLIN), zones(NEW_YORK)));
  });

  it('keeps every zone of a save that did not make a series, or where an edge had one', () => {
    expect(measured(zones(NEW_YORK), zones(BERLIN))).toEqual(as(zones(NEW_YORK), zones(BERLIN)));
    expect(measured(zones(NEW_YORK), zones(null))).toEqual(as(zones(NEW_YORK), zones(null)));
    expect(measured(zones(null), zones(BERLIN), false)).toEqual(as(zones(null), zones(BERLIN)));
    expect(measured(zones(null), zones(NEW_YORK), false)).toEqual(as(zones(null), zones(NEW_YORK)));
    expect(zonesAroundSave({ before: undefined, after: zones(BERLIN), becameSeries: true, deviceZone: BERLIN, defaultZone: BERLIN })).toEqual(
      as(undefined, zones(BERLIN)),
    );
    expect(zonesAroundSave({ before: zones(null), after: undefined, becameSeries: true, deviceZone: BERLIN, defaultZone: BERLIN })).toEqual(
      as(zones(null), undefined),
    );
    // A device whose zone is unknown: nothing to measure from.
    expect(zonesAroundSave({ before: zones(null), after: zones(BERLIN), becameSeries: true, deviceZone: null, defaultZone: null })).toEqual(
      as(zones(null), zones(BERLIN)),
    );
  });
});

describe('whether the carry asks each copy of the zones (asksCopyZones)', () => {
  const p = (changed: CarryField[]) => ({ changed });

  it("asks for a single's zone, an end changed alone, and a save that got times of day", () => {
    expect(asksCopyZones('series', p(ZONES), after(zones(BERLIN)), null)).toBe(true);
    expect(asksCopyZones('series', p(['end_zone']), after(zones(BERLIN, NEW_YORK)), null)).toBe(true);
    expect(asksCopyZones('series', p(TIMED), after(zones(null)), null)).toBe(true);
  });

  it("leaves a series' start zone moved with an answer to zone_carry, but not its end alone", () => {
    const move = {} as Parameters<typeof asksCopyZones>[3];
    expect(asksCopyZones('series', p(ZONES), after(zones(BERLIN)), move)).toBe(false);
    expect(asksCopyZones('series', p(['end_zone']), after(zones(BERLIN, NEW_YORK)), move)).toBe(true);
  });

  it('does not ask past the whole series, for an all-day event, or without a zone change', () => {
    expect(asksCopyZones('occurrence', p(ZONES), after(zones(BERLIN)), null)).toBe(false);
    expect(asksCopyZones('future', p(ZONES), after(zones(BERLIN)), null)).toBe(false);
    // Turned all-day: no zone travels, a copy keeps its own.
    expect(asksCopyZones('series', p(TIMED), after(undefined, { all_day: true }), null)).toBe(false);
    expect(asksCopyZones('series', p(['title', 'start']), after(zones(BERLIN)), null)).toBe(false);
  });
});

describe("one copy's verdict on the changed event's zones (copyZonesVerdict, through the door)", () => {
  it("writes a single's zones onto a single copy (E12)", () => {
    expect(copyZonesVerdict(SINGLE, copy(BERLIN), after(zones(NEW_YORK)), ZONES, null, DEVICE)).toEqual({
      outcome: 'changed',
      tzid: NEW_YORK,
      end_tzid: NEW_YORK,
    });
  });

  it('refuses a copy of the other kind (K4)', () => {
    expect(
      copyZonesVerdict(SINGLE, copy(BERLIN, { recurrence: WEEKLY }), after(zones(NEW_YORK)), ZONES, null, DEVICE),
    ).toEqual({ outcome: 'refused', reason: 'a_series' });
    expect(copyZonesVerdict(BECAME_SERIES, copy(BERLIN), after(zones(NEW_YORK)), ZONES, null, DEVICE)).toEqual({
      outcome: 'refused',
      reason: 'not_a_series',
    });
  });

  it('names a series copy of an event that became a series as K4 does', () => {
    const series = copy(BERLIN, { recurrence: WEEKLY });
    // A series' start zone is zone_carry's, but this one moved on a single.
    expect(copyZonesVerdict(SERIES, series, after(zones(NEW_YORK)), ZONES, null, DEVICE)).toEqual({
      outcome: 'unchanged',
    });
    expect(copyZonesVerdict(BECAME_SERIES, series, after(zones(NEW_YORK)), ZONES, null, DEVICE)).toEqual({
      outcome: 'refused',
      reason: 'a_series',
    });
    // Its end alone is no start move: the copy takes it.
    expect(
      copyZonesVerdict(BECAME_SERIES, series, after(zones(BERLIN, NEW_YORK)), ['end_zone'], null, DEVICE),
    ).toEqual({ outcome: 'changed', tzid: BERLIN, end_tzid: NEW_YORK });
  });

  it('puts a single turning timed on a new event\'s zone where its calendar refuses the changed one (K12)', () => {
    expect(
      copyZonesVerdict(SINGLE, allDay(), after(zones(BERLIN)), TIMED, NEW_YORK_ONLY, DEVICE),
    ).toEqual({ outcome: 'onDefault', tzid: NEW_YORK, end_tzid: NEW_YORK, reason: 'zone_not_storable' });
    // A device whose zone the calendar cannot store either: no zone at all.
    expect(
      copyZonesVerdict(SINGLE, allDay(), after(zones(BERLIN)), TIMED, NEW_YORK_ONLY, deviceZoneFacts(BERLIN, [])),
    ).toEqual({ outcome: 'onDefault', tzid: null, end_tzid: null, reason: 'zone_not_storable' });
  });

  it('refuses a series turning timed where its calendar refuses the zone (K12)', () => {
    expect(
      copyZonesVerdict(SERIES, allDay({ recurrence: WEEKLY }), after(zones(BERLIN)), TIMED, NEW_YORK_ONLY, DEVICE),
    ).toEqual({ outcome: 'refused', reason: 'zone_not_storable' });
  });

  it('says nothing in a calendar that stores no zones (K7)', () => {
    expect(
      copyZonesVerdict(SINGLE, copy(null), after(zones(NEW_YORK)), ZONES, { time_zones: 'none' }, DEVICE),
    ).toEqual({ outcome: 'unchanged' });
  });
});

describe('what a copy is written with (copyZonesCarry)', () => {
  const changed: CarryField[] = ['start_zone', 'end_zone', 'title', 'start'];
  const timed = after(zones(BERLIN));

  it('writes the zones taken with every other change', () => {
    expect(copyZonesCarry({ outcome: 'changed', tzid: BERLIN, end_tzid: NEW_YORK }, changed, timed)).toEqual({
      fields: ['title', 'start'],
      zones: zones(BERLIN, NEW_YORK),
    });
    expect(
      copyZonesCarry({ outcome: 'onDefault', tzid: null, end_tzid: null, reason: 'zone_not_storable' }, TIMED, timed),
    ).toEqual({ fields: TIMED, zones: zones(null) });
  });

  it('keeps its own zones and gets the rest where it stands or refuses (146a, K4)', () => {
    expect(copyZonesCarry({ outcome: 'unchanged' }, changed, timed)).toEqual({
      fields: ['title', 'start'],
      zones: null,
    });
    expect(copyZonesCarry({ outcome: 'refused', reason: 'a_series' }, changed, timed)).toEqual({
      fields: ['title', 'start'],
      zones: null,
    });
  });

  it('keeps a copy refused while turning timed all-day, with the texts only (K12)', () => {
    expect(
      copyZonesCarry({ outcome: 'refused', reason: 'zone_not_storable' }, [...TIMED, 'title'], timed),
    ).toEqual({ fields: ['title'], zones: null });
  });
});

describe('the offer where each copy was asked (copyZonesOffer)', () => {
  const [a, b, c] = ['a', 'b', 'c'].map((id) => target(id));
  const moved: CopyZones = { outcome: 'changed', tzid: BERLIN, end_tzid: BERLIN };
  const timed = after(zones(BERLIN));

  it('carries to the copies that move and leaves out the ones already right', () => {
    const offer = copyZonesOffer(plan(ZONES, [a, b]), verdicts([[a, moved], [b, { outcome: 'unchanged' }]]), timed);
    expect(offer.from).toBe('copies');
    expect(offer.targets).toEqual([a]);
    expect(offer.nothingToCarry).toBe(false);
    expect(offer.silent).toBe(false);
  });

  it('says nothing where every copy stands on the zones and nothing else changed (K7)', () => {
    const offer = copyZonesOffer(plan(ZONES, [a]), verdicts([[a, { outcome: 'unchanged' }]]), timed);
    expect(offer.silent).toBe(true);
    expect(offer.nothingToCarry).toBe(true);
    // A skipped copy has to be named.
    expect(copyZonesOffer(plan(ZONES, [a], [c]), verdicts([[a, { outcome: 'unchanged' }]]), timed).silent).toBe(false);
  });

  it('keeps a copy its calendar refuses as a target, to name it, though it writes nothing', () => {
    const refusal: CopyZones = { outcome: 'refused', reason: 'zone_not_storable' };
    const offer = copyZonesOffer(plan(ZONES, [a, b]), verdicts([[a, moved], [b, refusal]]), timed);
    expect(offer.targets).toEqual([a, b]);
    expect(offer.refused).toEqual([{ target: b, verdict: refusal }]);
    expect(offer.timesStay).toBe(false);
    const alone = copyZonesOffer(plan(ZONES, [b]), verdicts([[b, refusal]]), timed);
    expect(alone.targets).toEqual([b]);
    expect(alone.nothingToCarry).toBe(true);
  });

  it('names a copy of the other kind apart, a target only where another field changed (K4)', () => {
    const series: CopyZones = { outcome: 'refused', reason: 'a_series' };
    const single: CopyZones = { outcome: 'refused', reason: 'not_a_series' };
    const zoneOnly = copyZonesOffer(plan(ZONES, [a, b]), verdicts([[a, series], [b, single]]), timed);
    expect(zoneOnly.aSeries).toEqual([a]);
    expect(zoneOnly.notASeries).toEqual([b]);
    expect(zoneOnly.refused).toEqual([]);
    expect(zoneOnly.targets).toEqual([]);
    expect(zoneOnly.nothingToCarry).toBe(true);
    const withTitle = copyZonesOffer(plan([...ZONES, 'title'], [a]), verdicts([[a, series]]), timed);
    expect(withTitle.targets).toEqual([a]);
    expect(withTitle.nothingToCarry).toBe(false);
  });

  it('names a copy of the other kind with its reason where the event got times of day (K12)', () => {
    const series: CopyZones = { outcome: 'refused', reason: 'a_series' };
    const offer = copyZonesOffer(plan(TIMED, [a]), verdicts([[a, series]]), timed);
    expect(offer.aSeries).toEqual([]);
    expect(offer.refused).toEqual([{ target: a, verdict: series }]);
    expect(offer.timesStay).toBe(true);
    expect(offer.targets).toEqual([a]);
  });

  it("lists a single on a new event's zone and writes it (K12)", () => {
    const onDefault: CopyZones = { outcome: 'onDefault', tzid: NEW_YORK, end_tzid: NEW_YORK, reason: 'zone_not_storable' };
    const offer = copyZonesOffer(plan(TIMED, [a]), verdicts([[a, onDefault]]), timed);
    expect(offer.onDefault).toEqual([{ target: a, verdict: onDefault }]);
    expect(offer.targets).toEqual([a]);
    expect(offer.nothingToCarry).toBe(false);
  });

  // Review round 1: a single copy of a series that got times of day lands
  // on the device's zone, the series' own.
  it("does not name a single whose new event's zone is the changed event's clock", () => {
    const onDefault: CopyZones = { outcome: 'onDefault', tzid: 'Asia/Calcutta', end_tzid: 'Asia/Calcutta', reason: 'not_a_series' };
    const offer = copyZonesOffer(plan(TIMED, [a]), verdicts([[a, onDefault]]), after(zones('Asia/Kolkata')));
    expect(offer.onDefault).toEqual([]);
    expect(offer.targets).toEqual([a]);
    // Without a zone it stands on each device's clock: named.
    const none: CopyZones = { outcome: 'onDefault', tzid: null, end_tzid: null, reason: 'not_a_series' };
    expect(copyZonesOffer(plan(TIMED, [a]), verdicts([[a, none]]), after(zones(null))).onDefault).toHaveLength(1);
    // Both edges must stand on the event's clocks: its end on another is named.
    const berlin: CopyZones = { outcome: 'onDefault', tzid: BERLIN, end_tzid: BERLIN, reason: 'not_a_series' };
    expect(copyZonesOffer(plan(TIMED, [a]), verdicts([[a, berlin]]), after(zones(BERLIN, NEW_YORK))).onDefault).toEqual([
      { target: a, verdict: berlin },
    ]);
  });

  it('counts a copy without a verdict as one to write', () => {
    const offer = copyZonesOffer(plan(ZONES, [a]), new Map(), timed);
    expect(offer.targets).toEqual([a]);
    expect(offer.silent).toBe(false);
  });
});

describe('which offer a carry makes (carryOfferFor)', () => {
  const a = target('a');
  const asked = { question: SINGLE, verdicts: { [carryTargetKey(a)]: { outcome: 'unchanged' } as CopyZones } };

  it("makes the copies' offer where they were asked, and none past the whole series", () => {
    const input = {
      plan: plan(ZONES, [a]),
      after: after(zones(BERLIN)),
      zoneMoved: false,
      zoneVerdicts: null,
      occurrences: null,
      future: null,
    };
    expect(carryOfferFor({ ...input, scope: 'series', copyZones: asked })?.from).toBe('copies');
    expect(carryOfferFor({ ...input, scope: 'series', copyZones: null })).toBeNull();
    expect(carryOfferFor({ ...input, scope: 'occurrence', copyZones: asked })).toBeNull();
    expect(carryOfferFor({ ...input, scope: 'future', copyZones: asked })).toBeNull();
  });
});

describe('what the offer says (carryOfferText)', () => {
  const [a, b, c, x] = ['a', 'b', 'c', 'x'].map((id) => target(id));
  const text = (p: CarryPlan, offer: ReturnType<typeof copyZonesOffer>, zonesTo = zones(BERLIN), ownClock = true) =>
    carryOfferText({ plan: p, offer, zonesTo, ownClock, calendarName, t: de });

  it('names a refused copy without "Ihre Zeiten bleiben" where it gets the other changes', () => {
    const p = plan([...ZONES, 'title'], [x]);
    const { offerMessage, zoneReasons } = text(
      p,
      copyZonesOffer(p, verdicts([[x, { outcome: 'refused', reason: 'zone_not_storable' }]]), after(zones(BERLIN))),
    );
    expect(zoneReasons).toEqual([
      'Die Kopie in Exchange bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Berlin nicht speichern.',
    ]);
    expect(offerMessage).toContain('(Zeitzone: Berlin, Titel) mitziehen?');
    expect(offerMessage).toContain('Eine Kopie bekommt die Zeitzone nicht.');
  });

  it('says "Ihre Zeiten bleiben" where the event got times of day the copy does not get (K12)', () => {
    const p = plan([...TIMED, 'title'], [x]);
    const { zoneReasons } = text(
      p,
      copyZonesOffer(p, verdicts([[x, { outcome: 'refused', reason: 'zone_not_storable' }]]), after(zones(BERLIN))),
    );
    expect(zoneReasons).toEqual([
      'Die Kopie in Exchange bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Berlin nicht speichern. Ihre Zeiten bleiben.',
    ]);
  });

  it("names a single on a new event's zone with that zone, or with none (K12)", () => {
    const p = plan(TIMED, [x, c], [b]);
    const offer = copyZonesOffer(
      p,
      verdicts([
        [x, { outcome: 'onDefault', tzid: NEW_YORK, end_tzid: NEW_YORK, reason: 'zone_not_storable' }],
        [c, { outcome: 'onDefault', tzid: null, end_tzid: null, reason: 'zone_not_storable' }],
      ]),
      after(zones(BERLIN)),
    );
    const { offerMessage, zoneReasons } = text(p, offer);
    expect(zoneReasons).toEqual([
      'Die Kopie in Exchange bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Berlin nicht speichern. Ihre Uhrzeiten stehen auf New York, wie bei einem neuen Termin dort.',
      'Die Kopie in Verein bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Berlin nicht speichern. Sie bekommt keine eigene Zeitzone, wie ein neuer Termin dort.',
    ]);
    // Both, and the read-only copy.
    expect(offerMessage).toContain('3 Kopien bekommen die Zeitzone nicht.');
  });

  it('names the copies of the other kind once, and never says they lose the times (K4)', () => {
    const p = plan([...ZONES, 'start', 'title'], [a, b]);
    const offer = copyZonesOffer(
      p,
      verdicts([
        [a, { outcome: 'refused', reason: 'a_series' }],
        [b, { outcome: 'refused', reason: 'not_a_series' }],
      ]),
      after(zones(BERLIN)),
    );
    expect(text(p, offer).zoneReasons).toEqual([
      'Die Kopie in Familie ist dort keine Serie; die Zeitzone gilt für sie nicht.',
      'Die Kopie in Arbeit ist dort eine Serie; die Zeitzone gilt für sie nicht.',
    ]);
    // Named apart, not counted as refused.
    expect(text(p, offer).offerMessage).not.toMatch(/bekommen? die Zeitzone nicht\./);
  });

  it("names a single's edge without a zone by the device's clock, a series' by UTC", () => {
    const p = plan(ZONES, [a]);
    const offer = copyZonesOffer(p, verdicts([[a, { outcome: 'changed', tzid: null, end_tzid: null }]]), after(zones(null)));
    expect(text(p, offer, zones(null), true).offerMessage).toContain(
      '(Zeitzone: keine eigene) mitziehen?',
    );
    expect(text(p, offer, zones(null), false).offerMessage).not.toContain('keine eigene');
  });
});

describe('what the carry reports of a copy (copyZonesReport)', () => {
  const report = (
    verdict: CopyZones,
    written: boolean,
    changed: CarryField[] = ZONES,
    offered: CopyZones | null = verdict,
    copy: ReturnType<typeof zones> | null = zones(BERLIN),
  ) =>
    copyZonesReport({
      verdict,
      offered,
      copy,
      written,
      calendar: 'Exchange',
      changed,
      after: after(zones(BERLIN)),
      zonesTo: zones(BERLIN),
      t: de,
    });
  const refusal: CopyZones = { outcome: 'refused', reason: 'zone_not_storable' };

  it('says a refused copy was changed without the zones, or not at all', () => {
    expect(report(refusal, true)).toBe(
      'Die Kopie in Exchange wurde ohne die Zeitzone geändert: dieser Kalender kann die Zeitzone Berlin nicht speichern.',
    );
    expect(report(refusal, false)).toBe(
      'Die Kopie in Exchange wurde nicht geändert: dieser Kalender kann die Zeitzone Berlin nicht speichern.',
    );
  });

  it("says a single on a new event's zone with that zone (K12)", () => {
    expect(
      report({ outcome: 'onDefault', tzid: NEW_YORK, end_tzid: NEW_YORK, reason: 'zone_not_storable' }, true, TIMED),
    ).toBe(
      'Die Kopie in Exchange wurde ohne die Zeitzone geändert: dieser Kalender kann die Zeitzone Berlin nicht speichern. Ihre Uhrzeiten stehen auf New York, wie bei einem neuen Termin dort.',
    );
  });

  it('says nothing of a copy that took the zones, or of the other kind (named in the offer, K4)', () => {
    expect(report({ outcome: 'changed', tzid: BERLIN, end_tzid: BERLIN }, true)).toBeNull();
    expect(report({ outcome: 'unchanged' }, true)).toBeNull();
    expect(report({ outcome: 'refused', reason: 'a_series' }, true)).toBeNull();
    // On a new event's zone that is the changed event's clock (Berlin).
    expect(
      report({ outcome: 'onDefault', tzid: BERLIN, end_tzid: BERLIN, reason: 'not_a_series' }, true, TIMED),
    ).toBeNull();
    // Where the event got times of day, it keeps its own and is named (K12).
    expect(report({ outcome: 'refused', reason: 'a_series' }, false, TIMED)).toBe(
      'Die Kopie in Exchange wurde nicht geändert: sie ist dort eine Serie.',
    );
  });

  // Review round 2: an earlier pass wrote it, its answer lost; the retry
  // finds the copy on that zone already and writes the rest again.
  it("says a single on a new event's zone also where a retry finds it there already (K12)", () => {
    const onDefault: CopyZones = { outcome: 'onDefault', tzid: NEW_YORK, end_tzid: NEW_YORK, reason: 'zone_not_storable' };
    const unchanged: CopyZones = { outcome: 'unchanged' };
    expect(report(unchanged, true, TIMED, onDefault, zones(NEW_YORK))).toBe(
      'Die Kopie in Exchange wurde ohne die Zeitzone geändert: dieser Kalender kann die Zeitzone Berlin nicht speichern. Ihre Uhrzeiten stehen auf New York, wie bei einem neuen Termin dort.',
    );
    // Nothing written: nothing of it to say.
    expect(report(unchanged, false, TIMED, onDefault, zones(NEW_YORK))).toBeNull();
    // Review round 3: a copy that got times of day on another zone
    // meanwhile keeps that one, and is not said to stand on New York.
    expect(report(unchanged, true, TIMED, onDefault, zones('America/Chicago'))).toBeNull();
    expect(report(unchanged, true, TIMED, onDefault, zones(NEW_YORK, 'America/Chicago'))).toBeNull();
    expect(report(unchanged, true, TIMED, onDefault, zones(null))).toBeNull();
    expect(report(unchanged, true, TIMED, onDefault, null)).toBeNull();
  });

  it("names a single on a new event's zone where only its start is on the event's clock", () => {
    expect(
      copyZonesReport({
        verdict: { outcome: 'onDefault', tzid: BERLIN, end_tzid: BERLIN, reason: 'not_a_series' },
        offered: null,
        copy: null,
        written: true,
        calendar: 'Exchange',
        changed: TIMED,
        after: after(zones(BERLIN, NEW_YORK)),
        zonesTo: zones(BERLIN, NEW_YORK),
        t: de,
      }),
    ).not.toBeNull();
  });
});

describe('a copy of the other kind the offer did not name (copyZonesReport, review round 1)', () => {
  const said = (offered: CopyZones | null, written: boolean) =>
    copyZonesReport({
      verdict: { outcome: 'refused', reason: 'a_series' },
      offered,
      copy: zones(null),
      written,
      calendar: 'Privat',
      changed: ZONES,
      after: after(zones(BERLIN)),
      zonesTo: zones(BERLIN),
      t: de,
    });

  it('says it in the report where its read failed before the offer, or it changed since', () => {
    expect(said(null, false)).toBe('Die Kopie in Privat wurde nicht geändert: sie ist dort eine Serie.');
    expect(said({ outcome: 'changed', tzid: BERLIN, end_tzid: BERLIN }, true)).toBe(
      'Die Kopie in Privat wurde ohne die Zeitzone geändert: sie ist dort eine Serie.',
    );
  });
});

describe('the verdicts before the offer opens (copyZonesBeforeOffer)', () => {
  it('asks each copy as read, and leaves out one whose read fails', async () => {
    const [a, b, c] = ['a', 'b', 'c'].map((id) => target(id));
    const rows: Record<string, ReturnType<typeof copy> | null> = { 'ev-a': copy(BERLIN), 'ev-b': null };
    const result = await copyZonesBeforeOffer({
      plan: plan(ZONES, [a, b, c]),
      after: after(zones(NEW_YORK)),
      question: SINGLE,
      calendarOf: () => undefined,
      read: (id) => (id === 'ev-c' ? Promise.reject(new Error('offline')) : Promise.resolve(rows[id])),
      device: DEVICE,
    });
    expect(result).toEqual({
      [carryTargetKey(a)]: { outcome: 'changed', tzid: NEW_YORK, end_tzid: NEW_YORK },
    });
  });
});
