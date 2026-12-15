import { describe, expect, it } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/groupZoneCarry.json';
import de from '../../locales/de/translation.json';
import {
  carryFieldNames,
  carryTargetKey,
  planCarry,
  textFields,
  zoneCarry,
  zoneOffer,
  zoneRefusalText,
  type CarryableFields,
  type CarryPlan,
  type CarryTarget,
  type EventGroup,
  type ZoneCarry,
  type ZoneCarryQuestion,
  type ZoneCarryRefusal,
  type ZoneSeriesRefused,
} from '@aperio/shared';

/**
 * Carrying a series' zone change to its copies (stage 13 of
 * DESIGN-series-time-zone.md, 143a to 146a), pinned by
 * `crates/cal-core/tests/fixtures/groupZoneCarry.json`: every row through the
 * door this surface installs, the real WebAssembly module. The core and the
 * phone's bridge read the same file.
 */
describe('zoneCarry contract (WebAssembly door and shared shell)', () => {
  // Anti-silence: the rows the decisions and the closed holes turn on.
  it('still carries the rows the rule turns on', () => {
    const names = new Set(contract.rows.map((row) => row.name));
    for (const needed of [
      'a-true-copy-as-they-fall-now',
      'a-true-copy-as-the-rule-says',
      'a-copy-in-the-other-half-year-comes-to-the-series-hour',
      'copy-in-june-anchor-in-january-as-they-fall-now',
      'a-copy-an-hour-later-keeps-its-distance',
      'a-copy-already-repaired-is-unchanged',
      'a-copy-already-repaired-gets-a-new-end',
      'a-copy-in-vienna-keeps-vienna',
      'troll-on-a-calendar-that-cannot-store-it',
      'a-copy-without-a-rule',
      'every-other-week-in-the-other-parity',
      'a-move-into-the-spring-gap',
      'zone-then-a-date-says-only-the-zone-days',
      'a-repaired-copy-takes-a-later-time',
      'a-repaired-weekday-copy-is-unchanged',
      'a-true-weekday-copy-follows-the-series',
      'a-copy-equal-to-the-saved-series-across-autumn',
      'a-copy-on-a-set-position-is-off-pattern',
      // Event zone stage 3 (3.6): the end's zone is its own value (E7), and
      // the calendar judges as the editor's save (E4, T4, H3).
      'an-end-that-did-not-change-stays-the-copys',
      'a-linked-end-goes-with-its-start',
      'a-linked-end-goes-with-its-start-where-the-calendar-keeps-no-end',
      'a-linked-end-on-another-clock-than-the-series-goes-with-its-start',
      'an-end-of-its-own-on-utc-stays-beside-a-start-on-another-clock',
      'an-end-on-a-name-tzdata-does-not-know-stays-as-read',
      'an-end-moved-in-a-calendar-without-zones-says-nothing',
      'an-end-moved-in-a-calendar-without-zones-takes-none',
      'an-end-moved-in-a-calendar-without-zones-keeps-a-utc-name-as-read',
      'to-utc-in-a-calendar-without-zones-takes-both-edges-without-one',
      'the-end-moves-to-its-own-new-zone',
      'a-copy-on-the-new-start-gets-only-the-new-end',
      'an-end-the-calendar-cannot-store',
      'two-clocks-where-the-calendar-keeps-no-end',
      'to-utc-where-the-calendar-cannot-take-a-zone-away',
      'an-end-moved-to-utc-where-the-calendar-cannot-take-a-zone-away',
      'a-copy-on-the-new-start-whose-end-would-be-a-second-clock-where-the-calendar-keeps-no-end',
      // Event zone stage 3 (3.8c): the tail, from each one's own cut.
      'from-a-cut-a-true-copy-cut-there-takes-the-tails-answer',
      'from-a-cut-a-copy-an-hour-later-keeps-its-distance',
      'from-a-cut-a-fortnightly-copy-cut-a-week-later-is-off-pattern',
      'from-the-first-occurrence-the-tail-is-the-whole-series',
    ]) {
      expect(names, `fixture lost ${needed}`).toContain(needed);
    }
  });

  for (const row of contract.rows) {
    it(`answers ${row.name}`, () => {
      expect(zoneCarry(row.question as ZoneCarryQuestion), row.note).toEqual(row.expect);
    });
  }
});

const target = (event_id: string, writable = true): CarryTarget => ({
  calendar_id: `cal-${event_id}`,
  event_id,
  title: `Kopie ${event_id}`,
  writable,
});

const plan = (changed: CarryPlan['changed'], targets: CarryTarget[], skipped: CarryTarget[] = []): CarryPlan => ({
  changed,
  targets,
  skipped,
  worth_carrying: true,
});

const changed = (zoneDays: number): ZoneCarry => ({
  outcome: 'changed',
  rrule: 'FREQ=WEEKLY;BYDAY=MO',
  start: '2027-01-04T08:00:00Z',
  end: '2027-01-04T09:00:00Z',
  exceptions: [],
  tzid: 'Europe/Berlin',
  end_tzid: 'Europe/Berlin',
  shiftMinutes: 60,
  zoneDays,
});
const unchanged: ZoneCarry = { outcome: 'unchanged' };
const notASeries: ZoneCarry = { outcome: 'refused', reason: 'not_a_series' };
const offPattern: ZoneCarry = { outcome: 'refused', reason: 'off_pattern' };
const skippedTime: ZoneCarry = { outcome: 'refused', reason: 'rule_cannot_move', rule: 'skipped_time' };

/** A series' zone change at both edges, as a linked pick makes it. */
const ZONES: CarryPlan['changed'] = ['start_zone', 'end_zone'];

const verdicts = (pairs: [CarryTarget, ZoneCarry][]) =>
  new Map(pairs.map(([copy, verdict]) => [carryTargetKey(copy), verdict]));

describe('the offer after a zone change (zoneOffer)', () => {
  const [a, b, c, d] = ['a', 'b', 'c', 'd'].map((id) => target(id));

  it('carries to the copies that move and leaves out the ones already right', () => {
    const offer = zoneOffer(
      plan(ZONES, [a, b, c]),
      verdicts([
        [a, changed(0)],
        [b, unchanged],
        [c, changed(-1)],
      ]),
    );
    expect(offer.targets).toEqual([a, c]);
    expect(offer.days).toEqual([{ days: -1, count: 1 }]);
    expect(offer.nothingToCarry).toBe(false);
    expect(offer.silent).toBe(false);
  });

  it('keeps a copy already right when a text field changed, for that field', () => {
    const offer = zoneOffer(plan([...ZONES, 'title'], [b]), verdicts([[b, unchanged]]));
    expect(offer.targets).toEqual([b]);
    expect(offer.nothingToCarry).toBe(false);
    expect(offer.silent).toBe(false);
  });

  it('says nothing when every copy already stands as the series does', () => {
    const offer = zoneOffer(
      plan(ZONES, [a, b]),
      verdicts([
        [a, unchanged],
        [b, unchanged],
      ]),
    );
    expect(offer.targets).toEqual([]);
    expect(offer.nothingToCarry).toBe(true);
    expect(offer.silent).toBe(true);
  });

  it('is not silent while a copy was skipped: it has to be named', () => {
    const offer = zoneOffer(plan(ZONES, [a], [target('r', false)]), verdicts([[a, unchanged]]));
    expect(offer.silent).toBe(false);
    expect(offer.nothingToCarry).toBe(true);
  });

  it('counts a copy without a verdict as a target that is written', () => {
    const offer = zoneOffer(plan(ZONES, [a]), new Map());
    expect(offer.targets).toEqual([a]);
    expect(offer.nothingToCarry).toBe(false);
    expect(offer.silent).toBe(false);
  });

  it('names the series that refuse the zone and still carries their text fields (146a)', () => {
    const offer = zoneOffer(
      plan([...ZONES, 'title'], [a, b]),
      verdicts([
        [a, offPattern],
        [b, skippedTime],
      ]),
    );
    expect(offer.targets).toEqual([a, b]);
    expect(offer.refused).toEqual([
      { target: a, verdict: offPattern },
      { target: b, verdict: skippedTime },
    ]);
    expect(offer.nothingToCarry).toBe(false);
  });

  it('writes nothing to a refusing series when only the zone changed', () => {
    const offer = zoneOffer(plan(ZONES, [a]), verdicts([[a, offPattern]]));
    expect(offer.refused).toEqual([{ target: a, verdict: offPattern }]);
    expect(offer.nothingToCarry).toBe(true);
    expect(offer.silent).toBe(false);
  });

  // Hole 2: a single-event copy on a zone-only save stayed a target, the
  // carry wrote it unchanged and reported "Eine Kopie aktualisiert".
  it('leaves a copy that is no series out of the targets when only the zone changed', () => {
    const offer = zoneOffer(plan(ZONES, [d]), verdicts([[d, notASeries]]));
    expect(offer.notASeries).toEqual([d]);
    expect(offer.targets).toEqual([]);
    expect(offer.nothingToCarry).toBe(true);
    expect(offer.silent).toBe(false);
  });

  it('carries the text fields to a copy that is no series there', () => {
    const offer = zoneOffer(plan([...ZONES, 'start', 'title'], [d]), verdicts([[d, notASeries]]));
    expect(offer.notASeries).toEqual([d]);
    expect(offer.targets).toEqual([d]);
    expect(offer.nothingToCarry).toBe(false);
  });

  // PR 4 review round 1: the series' start and end are its instants, and a
  // single event elsewhere took them as its own.
  it('carries no start or end to a copy that is no series there', () => {
    const offer = zoneOffer(plan([...ZONES, 'start', 'end'], [d]), verdicts([[d, notASeries]]));
    expect(offer.notASeries).toEqual([d]);
    expect(offer.targets).toEqual([]);
    expect(offer.nothingToCarry).toBe(true);
  });

  it('groups the day moves by how far, earliest first', () => {
    const offer = zoneOffer(
      plan(ZONES, [a, b, c, d]),
      verdicts([
        [a, changed(1)],
        [b, changed(-1)],
        [c, changed(-1)],
        [d, changed(0)],
      ]),
    );
    expect(offer.days).toEqual([
      { days: -1, count: 2 },
      { days: 1, count: 1 },
    ]);
  });
});

// Hole 0: the day move is read on the new clock before and after, so the
// offer says what the user's own answer said (138a): nothing as they fall
// now, a day earlier ("vor") as the rule says.
describe('the day move the offer says, through the door', () => {
  const rowNamed = (name: string) => {
    const row = contract.rows.find((r) => r.name === name);
    if (!row) throw new Error(`fixture lost ${name}`);
    return row.question as ZoneCarryQuestion;
  };
  const copy = target('copy');

  it('says no day move as they fall now', () => {
    const verdict = zoneCarry(rowNamed('a-true-copy-as-they-fall-now'));
    expect(zoneOffer(plan(ZONES, [copy]), verdicts([[copy, verdict]])).days).toEqual([]);
  });

  it('says a day earlier as the rule says', () => {
    const verdict = zoneCarry(rowNamed('a-true-copy-as-the-rule-says'));
    expect(zoneOffer(plan(ZONES, [copy]), verdicts([[copy, verdict]])).days).toEqual([
      { days: -1, count: 1 },
    ]);
  });
});

describe('what goes to a copy whatever its zone does (textFields)', () => {
  it('is the title, the location and the description, in the plan order', () => {
    expect(
      textFields(['start_zone', 'end_zone', 'title', 'start', 'end', 'all_day', 'location', 'description']),
    ).toEqual(['title', 'location', 'description']);
    expect(textFields(['start_zone', 'end_zone', 'start', 'end'])).toEqual([]);
  });
});

describe('the reason a series does not get the zone (zoneRefusalText)', () => {
  const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values ?? {})}`;
  const refusal = (verdict: ZoneCarry) => verdict as ZoneSeriesRefused;
  const to = (tzid: string | null, end_tzid = tzid) => ({ tzid, end_tzid });

  it("names the calendar's reason with the zone's city", () => {
    expect(
      zoneRefusalText(
        refusal({ outcome: 'refused', reason: 'zone_not_storable' }),
        to('America/New_York', 'Europe/London'),
        t,
      ),
    ).toBe('dialogs.eventGroupCarry.zoneRefusal.zone_not_storable {"zone":"New York"}');
    expect(zoneRefusalText(refusal(offPattern), to('Europe/Berlin'), t)).toBe(
      'dialogs.eventGroupCarry.zoneRefusal.off_pattern {"zone":"Berlin"}',
    );
  });

  it("names the end's city where the end's zone is the one not stored (E7)", () => {
    expect(
      zoneRefusalText(
        refusal({ outcome: 'refused', reason: 'end_zone_not_storable' }),
        to('Europe/Berlin', 'America/New_York'),
        t,
      ),
    ).toBe('dialogs.eventGroupCarry.zoneRefusal.end_zone_not_storable {"zone":"New York"}');
  });

  it("says a rule's own reason as the zone question does", () => {
    expect(zoneRefusalText(refusal(skippedTime), to('Europe/Berlin'), t)).toBe(
      'dialogs.moveScope.refusal.skipped_time {"clock":"Berlin"}',
    );
  });

  // The key is built from the reason, so a reason the core gains (3.8:
  // `carved_out`, `occurrence_zone`) without a sentence would be read out as
  // its key. Every reason but the rule's, which says its own, is listed here,
  // and the compiler holds the list to the core's (the locales test holds
  // English to German).
  const SAID: Record<Exclude<ZoneCarryRefusal, 'rule_cannot_move'>, true> = {
    not_a_series: true,
    a_series: true,
    all_day: true,
    zones_read_only: true,
    carved_out: true,
    occurrence_zone: true,
    zone_not_storable: true,
    end_zone_not_storable: true,
    end_zone: true,
    keeps_zone: true,
    off_pattern: true,
  };

  it.each(Object.keys(SAID))('has a sentence for %s', (reason) => {
    const sentences = de.dialogs.eventGroupCarry.zoneRefusal as Record<string, string>;
    expect(sentences[reason], reason).toEqual(expect.any(String));
  });
});

describe('the changed fields as the question names them (carryFieldNames)', () => {
  const t = (key: string, values?: Record<string, unknown>) =>
    values ? `${key.split('.').pop()}=${String(values.zone)}` : (key.split('.').pop() ?? key);

  it('names both edges as one zone where they changed onto one city', () => {
    expect(
      carryFieldNames(
        ['start_zone', 'end_zone', 'title'],
        { tzid: 'America/New_York', end_tzid: 'America/New_York' },
        t,
      ),
    ).toEqual(['zone=New York', 'title']);
  });

  it('names each edge where they differ, or where only one changed (E7)', () => {
    expect(
      carryFieldNames(['start_zone', 'end_zone'], { tzid: 'Europe/Berlin', end_tzid: 'Europe/London' }, t),
    ).toEqual(['start_zone=Berlin', 'end_zone=London']);
    expect(carryFieldNames(['end_zone'], { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' }, t)).toEqual([
      'end_zone=Berlin',
    ]);
    expect(carryFieldNames(['start_zone', 'start'], { tzid: 'Asia/Tokyo', end_tzid: 'Europe/Berlin' }, t)).toEqual([
      'start_zone=Tokyo',
      'start',
    ]);
  });
});

describe('a zone change in the plan (143a)', () => {
  const group: EventGroup = {
    id: 'g1',
    created_at: '2026-11-20T12:00:00Z',
    updated_at: '2026-11-20T12:00:00Z',
    members: ['a', 'b', 'c'].map((id, i) => ({
      calendar_id: `cal-${id}`,
      event_id: id,
      title: 'Wochenplanung',
      starts_at: '2026-11-02T08:00:00Z',
      added_at: `2026-11-20T12:00:0${i}Z`,
    })),
  };
  const fields = (tzid: string | null, over: Partial<CarryableFields> = {}): CarryableFields => ({
    title: 'Wochenplanung',
    start: '2026-11-02T08:00:00Z',
    end: '2026-11-02T09:00:00Z',
    all_day: false,
    location: null,
    description: null,
    zone: { tzid, end_tzid: tzid },
    ...over,
  });
  const anchor = { calendar_id: 'cal-a', event_id: 'a' };

  it('names the zone first, and offers a zone-only change', () => {
    const plan = planCarry(
      group,
      anchor,
      fields(null),
      fields('America/New_York', { title: 'Neu' }),
      () => true,
      (_cal, ev) => ev,
    );
    expect(plan.changed).toEqual(['start_zone', 'end_zone', 'title']);
    const zoneOnly = planCarry(group, anchor, fields(null), fields('Europe/Berlin'), () => true, (_c, ev) => ev);
    expect(zoneOnly.changed).toEqual(['start_zone', 'end_zone']);
    expect(zoneOnly.worth_carrying).toBe(true);
  });

  it("names an end's own zone alone (E7)", () => {
    const plan = planCarry(
      group,
      anchor,
      fields('Europe/Berlin'),
      fields('Europe/Berlin', { zone: { tzid: 'Europe/Berlin', end_tzid: 'Europe/London' } }),
      () => true,
      (_c, ev) => ev,
    );
    expect(plan.changed).toEqual(['end_zone']);
  });

  it('offers a zone change with every other copy read-only, to name them', () => {
    const plan = planCarry(group, anchor, fields(null), fields('Europe/Berlin'), () => false, (_c, ev) => ev);
    expect(plan.targets).toEqual([]);
    expect(plan.skipped).toHaveLength(2);
    expect(plan.worth_carrying).toBe(true);
  });

  it('reads one zone under two names as no change', () => {
    const plan = planCarry(group, anchor, fields('Asia/Calcutta'), fields('Asia/Kolkata'), () => true, (_c, ev) => ev);
    expect(plan.changed).toEqual([]);
  });
});
