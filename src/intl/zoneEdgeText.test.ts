import { describe, expect, it } from 'vitest';

import {
  edgeButtonLabel,
  edgeClockName,
  edgeReadOnlyLine,
  edgeRefusedAnnouncement,
  edgeTimeText,
  edgeTitle,
  edgeUnchangedAnnouncement,
  edgeWaitAnnouncement,
  edgeZoneSentences,
  fieldsAt,
  keepRuleZoneQuestion,
  keepRuleZoneRefusedText,
  keepingWallTimes,
  repeatClockSentence,
  zoneChoiceEntry,
  zoneOffsets,
  zonePickAnnouncement,
  zoneSaveRefusalText,
  zoneScopeAnnouncement,
  type ClockFields,
  type EdgeMoves,
  type EdgeView,
  type EventZoneState,
  type EventZoneView,
  type ReadOnlyReason,
  type ZoneEdge,
} from '@aperio/shared';
import i18n from '../i18n';

/**
 * What the editors say about the zone of each edge (step 2e-2 of
 * DESIGN-event-time-zone.md, T12): the edge's words, the one announcement
 * after a pick with the edge that followed it (E9), the sentences after the
 * end time, the read-only lines (H13), why a save is refused, the repeat
 * sentence (H2), the sentence after a switch of the scope (H12) and the
 * question when the new zone must wait at the save (H10). In German; every
 * verdict is the core's, given here as it answers.
 */

const de = i18n.getFixedT('de');
const en = i18n.getFixedT('en');
const NEW_YORK = { kind: 'zone', tzid: 'America/New_York' } as const;
const TOKYO = { kind: 'zone', tzid: 'Asia/Tokyo' } as const;
const BERLIN = { kind: 'zone', tzid: 'Europe/Berlin' } as const;

/** Monday 14 September 2026, 09:00 to 10:00 in New York. */
const nineInNewYork = (): ClockFields =>
  fieldsAt('2026-09-14T13:00:00.000Z', '2026-09-14T14:00:00.000Z', NEW_YORK);

const edge = (over: Partial<EdgeView> = {}): EdgeView => ({
  placement: 'picker',
  clock: NEW_YORK,
  zone: 'America/New_York',
  unusable: null,
  notStorable: null,
  keepsZone: false,
  wait: null,
  marksUnusable: true,
  ...over,
});

const view = (
  start: Partial<EdgeView> = {},
  end: Partial<EdgeView> = {},
  endZoneRefused = false,
  readOnly: ReadOnlyReason | null = null,
): EventZoneView => ({
  kind: 'series',
  start: edge(start),
  end: edge(end),
  calendarRefuses: null,
  endZoneRefused,
  ruleZone: 'Europe/Berlin',
  readOnly,
});

describe('the words of an edge', () => {
  it('names each edge as T12 does', () => {
    expect(edgeTitle('start', de)).toBe('Zeitzone Beginn');
    expect(edgeTitle('end', de)).toBe('Zeitzone Ende');
    expect(edgeButtonLabel('end', 'Berlin, Europa, UTC+01:00', de)).toBe('Zeitzone Ende: Berlin, Europa, UTC+01:00');
  });

  it('says a single without a zone as the row without a zone (E10), a series on UTC as UTC', () => {
    const offsets = zoneOffsets('2026-09-14T13:00:00.000Z', '2026-09-14T13:00:00.000Z');
    expect(zoneChoiceEntry(null, offsets, de, 'single')).toBe('Keine eigene Zeitzone (Uhr dieses Geräts)');
    expect(zoneChoiceEntry('Etc/UTC', offsets, de, 'single')).toBe('Keine eigene Zeitzone (Uhr dieses Geräts)');
    expect(zoneChoiceEntry(null, offsets, de)).toBe('UTC (ohne Sommerzeit)');
    expect(zoneChoiceEntry('Pacific Standard Time', offsets, de, 'single')).toBe(
      'Pacific Standard Time (Aperio kann diese Zeitzone nicht lesen; die Zeiten stehen auf der Uhr dieses Geräts)',
    );
    expect(edgeClockName({ kind: 'device' }, de)).toBe('Keine eigene Zeitzone (Uhr dieses Geräts)');
    expect(edgeClockName({ kind: 'zone', tzid: null }, de)).toBe('UTC');
  });

  it('says the times from the fields, each on its own clock, whatever zone this machine is in', () => {
    const fields = { ...nineInNewYork(), endClock: TOKYO, end: { date: '2026-09-15', time: '03:00', at: null } };
    expect(edgeTimeText(fields, 'start', 'de')).toBe('Montag, 14. September, 09:00');
    expect(edgeTimeText(fields, 'end', 'de')).toBe('Dienstag, 15. September, 03:00');
  });
});

describe('what a pick says, once', () => {
  it('names the edge, the one that followed, and the typed times on the new clock', () => {
    const typed = keepingWallTimes(nineInNewYork(), { start: TOKYO, end: TOKYO });
    expect(
      zonePickAnnouncement({
        edge: 'start',
        subject: 'event',
        clock: TOKYO,
        follower: 'end',
        moves: { start: { clock: TOKYO, keep: 'wall_times' }, end: { clock: TOKYO, keep: 'wall_times' } },
        fields: typed,
        startMoved: false,
        rewritten: null,
        language: 'de',
        t: de,
      }),
    ).toBe(
      'Zeitzone Beginn: Tokyo. Zeitzone Ende ebenfalls Tokyo. Die Uhrzeiten bleiben wie getippt und gelten jetzt auf dieser Uhr: Montag, 14. September, 09:00 bis 10:00.',
    );
  });

  it('says an edge that followed onto the device clock without naming the row', () => {
    const fields = fieldsAt('2026-09-14T13:00:00.000Z', '2026-09-14T14:00:00.000Z', { kind: 'device' });
    const said = zonePickAnnouncement({
      edge: 'start',
      subject: 'event',
      clock: { kind: 'device' },
      follower: 'end',
      moves: { start: { clock: { kind: 'device' }, keep: 'instants' }, end: { clock: { kind: 'device' }, keep: 'instants' } },
      fields,
      startMoved: false,
      rewritten: null,
      language: 'de',
      t: de,
    });
    expect(said).toMatch(
      /^Zeitzone Beginn: Keine eigene Zeitzone \(Uhr dieses Geräts\)\. Zeitzone Ende ebenfalls ohne eigene Zeitzone\. Der Termin beginnt /,
    );
  });

  it('names only the time of an end that moved alone', () => {
    const fields = fieldsAt('2026-09-14T13:00:00.000Z', '2026-09-14T14:00:00.000Z', NEW_YORK, BERLIN);
    const said = zonePickAnnouncement({
      edge: 'end',
      subject: 'series',
      clock: BERLIN,
      follower: null,
      moves: { end: { clock: BERLIN, keep: 'instants' } },
      fields,
      startMoved: false,
      rewritten: null,
      language: 'de',
      t: de,
    });
    expect(said).toBe('Zeitzone Ende: Berlin. Das Ende bleibt zum selben Zeitpunkt: Montag, 14. September, 16:00 auf dieser Uhr.');
  });

  it('never says Serie for a single', () => {
    const fields = keepingWallTimes(nineInNewYork(), { start: TOKYO, end: TOKYO });
    for (const keep of ['instants', 'wall_times'] as const) {
      const said = zonePickAnnouncement({
        edge: 'start',
        subject: 'event',
        clock: { kind: 'device' },
        follower: 'end',
        moves: { start: { clock: TOKYO, keep }, end: { clock: TOKYO, keep } },
        fields,
        startMoved: false,
        rewritten: null,
        language: 'de',
        t: de,
      });
      expect(said).not.toMatch(/Serie/);
    }
  });

  it('says where an answer moved the start and rewrote the rule', () => {
    const fields = fieldsAt('2026-09-15T13:00:00.000Z', '2026-09-15T14:00:00.000Z', NEW_YORK);
    const said = zonePickAnnouncement({
      edge: 'start',
      subject: 'series',
      clock: NEW_YORK,
      follower: 'end',
      moves: { start: { clock: NEW_YORK, keep: 'instants' }, end: { clock: NEW_YORK, keep: 'instants' } },
      fields,
      startMoved: true,
      rewritten: 'FREQ=WEEKLY;BYDAY=TU',
      language: 'de',
      t: de,
    });
    expect(said).toBe(
      'Zeitzone Beginn: New York. Zeitzone Ende ebenfalls New York. Die Serie beginnt jetzt am Dienstag, 15. September, 09:00 auf dieser Uhr. Wiederholt sich jeden Dienstag.',
    );
    // Fields that hold one occurrence (a whole series opened from it) say
    // the occurrence, not the series' start.
    const occurrence = zonePickAnnouncement({
      edge: 'start',
      subject: 'event',
      clock: NEW_YORK,
      follower: 'end',
      moves: { start: { clock: NEW_YORK, keep: 'instants' }, end: { clock: NEW_YORK, keep: 'instants' } },
      fields,
      startMoved: true,
      rewritten: null,
      language: 'de',
      t: de,
    });
    expect(occurrence).toBe(
      'Zeitzone Beginn: New York. Zeitzone Ende ebenfalls New York. Der Termin beginnt jetzt am Dienstag, 15. September, 09:00 auf dieser Uhr.',
    );
  });

  it("reads a rewritten rule's days from the series' start where the fields hold an occurrence", () => {
    // The fields hold a Wednesday; the series starts on a Monday, and its
    // rule takes the day from there.
    const fields = fieldsAt('2026-12-09T14:00:00.000Z', '2026-12-09T15:00:00.000Z', NEW_YORK);
    const said = (ruleDay: string | null) =>
      zonePickAnnouncement({
        edge: 'start',
        subject: 'event',
        clock: NEW_YORK,
        follower: 'end',
        moves: { start: { clock: NEW_YORK, keep: 'instants' }, end: { clock: NEW_YORK, keep: 'instants' } },
        fields,
        startMoved: false,
        rewritten: 'FREQ=WEEKLY',
        ruleDay,
        language: 'de',
        t: de,
      });
    expect(said('2026-11-02')).toMatch(/ Wiederholt sich jeden Montag\.$/);
    expect(said(null)).toMatch(/ Wiederholt sich jeden Mittwoch\.$/);
  });

  it('says why a pick changed nothing, per edge', () => {
    expect(edgeUnchangedAnnouncement('start', 'Berlin, Europa, UTC+01:00', de)).toBe(
      'Zeitzone Beginn nicht geändert: Berlin, Europa, UTC+01:00',
    );
    expect(edgeWaitAnnouncement('end', 'start', de)).toBe(
      'Zeitzone Ende nicht geändert: Speichere zuerst den geänderten Beginn, dann wähle die Zeitzone.',
    );
    expect(edgeWaitAnnouncement('start', 'times', de)).toBe(
      'Zeitzone Beginn nicht geändert: Gib zuerst einen gültigen Beginn und ein gültiges Ende ein.',
    );
    // Where this device cannot use the start's zone, the save is refused:
    // the start goes back first, as the refusal says (R3). An end that waits
    // for the start moves it too.
    for (const [edge, title] of [['start', 'Beginn'], ['end', 'Ende']] as const) {
      expect(edgeWaitAnnouncement(edge, 'start', de, true)).toBe(
        `Zeitzone ${title} nicht geändert: Setze zuerst den Beginn zurück, wähle dann die Zeitzone und ändere den Beginn danach.`,
      );
    }
    expect(edgeWaitAnnouncement('start', 'times', de, true)).toBe(
      'Zeitzone Beginn nicht geändert: Gib zuerst einen gültigen Beginn und ein gültiges Ende ein.',
    );
    // The clause's „sie“ is the series, which the sentence names.
    expect(edgeRefusedAnnouncement('start', 'set_position', 'Asia/Tokyo', de)).toBe(
      'Zeitzone Beginn nicht geändert, denn die Serie lässt sich so nicht verschieben: sie wählt eine Position im Zeitraum, etwa den letzten Werktag.',
    );
  });
});

describe('the sentences after the end time', () => {
  it('say a zone the calendar cannot store once, labelled with both edges that carry it', () => {
    expect(edgeZoneSentences(view({ notStorable: 'Asia/Tokyo' }, { notStorable: 'Asia/Tokyo' }), de)).toEqual([
      {
        label: 'Zeitzone Beginn und Ende',
        value: 'Dieser Kalender kann die Zeitzone Tokyo nicht speichern. Wähle eine andere Zeitzone oder einen anderen Kalender.',
      },
    ]);
    expect(
      edgeZoneSentences(view({ notStorable: 'Asia/Tokyo' }, { notStorable: 'Europe/Berlin' }), de).map((s) => s.label),
    ).toEqual(['Zeitzone Beginn', 'Zeitzone Ende']);
  });

  it('say an end of its own the calendar does not keep after Endzeit, and a refused zone once', () => {
    const sentences = edgeZoneSentences(view({ unusable: 'Asia/Tokyo' }, { unusable: 'Asia/Tokyo' }, true), de);
    expect(sentences).toEqual([
      { label: 'Zeitzone Beginn und Ende', value: 'Dieses Gerät kann die Zeitzone Tokyo nicht verwenden; die Zeiten stehen in UTC.' },
      {
        label: 'Zeitzone Ende',
        value:
          'Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle für Beginn und Ende dieselbe Zeitzone oder einen anderen Kalender.',
      },
    ]);
  });

  it('under lines to read name only another calendar', () => {
    const read = { placement: 'read_only' as const, notStorable: 'Asia/Tokyo' };
    expect(edgeZoneSentences(view(read, read, true, 'fixed'), de)).toEqual([
      {
        label: 'Zeitzone Beginn und Ende',
        value: 'Dieser Kalender kann die Zeitzone Tokyo nicht speichern. Wähle einen anderen Kalender.',
      },
      {
        label: 'Zeitzone Ende',
        value: 'Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle einen anderen Kalender.',
      },
    ]);
  });

  it('read an edge to read with why and where it can be changed (H13)', () => {
    // Under both scopes that change a series (K8), as the repeat line says.
    expect(edgeReadOnlyLine('start', 'Berlin, Europa, UTC+01:00', 'occurrence', de)).toEqual({
      label: 'Zeitzone Beginn',
      value:
        'Berlin, Europa, UTC+01:00. Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone; ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.',
    });
    expect(edgeReadOnlyLine('end', 'Keine eigene Zeitzone (Uhr dieses Geräts)', 'fixed', de).value).toBe(
      'Keine eigene Zeitzone (Uhr dieses Geräts)',
    );
    expect(edgeReadOnlyLine('end', 'New York', null, en).value).toBe('New York');
  });
});

describe('why a save is refused', () => {
  it('says a gap first, then the core verdict', () => {
    const gap: ClockFields = {
      startClock: BERLIN,
      endClock: BERLIN,
      start: { date: '2026-03-29', time: '02:30', at: null },
      end: { date: '2026-03-29', time: '04:00', at: null },
    };
    expect(
      zoneSaveRefusalText({ fields: gap, refusal: { reason: 'end_zone' }, readOnly: null, language: 'de', t: de }),
    ).toMatch(/^02:30 gibt es am 29\. März 2026 in Berlin nicht/);
    const fields = nineInNewYork();
    const say = (refusal: Parameters<typeof zoneSaveRefusalText>[0]['refusal']) =>
      zoneSaveRefusalText({ fields, refusal, readOnly: null, language: 'de', t: de });
    expect(say(undefined)).toBeNull();
    expect(say({ reason: 'not_storable', edge: 'end', zone: 'Asia/Tokyo' })).toBe(
      'Dieser Kalender kann die Zeitzone Tokyo nicht speichern. Wähle eine andere Zeitzone oder einen anderen Kalender.',
    );
    expect(say({ reason: 'keeps_zone', edge: 'start' })).toBe(
      'Dieser Kalender kann einem Termin seine Zeitzone nicht nehmen. Wähle unter Zeitzone Beginn eine Zeitzone.',
    );
    expect(say({ reason: 'unusable', zone: 'Asia/Tokyo' })).toMatch(/^Dieses Gerät kann die Zeitzone Tokyo nicht verwenden/);
    // Where the start's picker waits for the moved start, the start goes
    // back first ("Nach Stufe 3: kleine Reste", R3).
    expect(
      zoneSaveRefusalText({
        fields,
        refusal: { reason: 'unusable', zone: 'Asia/Tokyo' },
        readOnly: null,
        undo: 'start',
        language: 'de',
        t: de,
      }),
    ).toBe(
      'Dieses Gerät kann die Zeitzone Tokyo nicht verwenden, deshalb lassen sich geänderte Zeiten oder eine geänderte Wiederholung nicht speichern. ' +
        'Setze zuerst den Beginn zurück, wähle dann eine andere Zeitzone und ändere den Beginn danach.',
    );
  });

  it('names only what goes under lines to read: another calendar', () => {
    const fields = nineInNewYork();
    const say = (refusal: Parameters<typeof zoneSaveRefusalText>[0]['refusal'], readOnly: ReadOnlyReason) =>
      zoneSaveRefusalText({ fields, refusal, readOnly, language: 'de', t: de });
    expect(say({ reason: 'not_storable', edge: 'start', zone: 'Asia/Tokyo' }, 'fixed')).toBe(
      'Dieser Kalender kann die Zeitzone Tokyo nicht speichern. Wähle einen anderen Kalender.',
    );
    expect(say({ reason: 'end_zone' }, 'occurrence')).toBe(
      'Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle einen anderen Kalender.',
    );
  });
});

describe('the sentence after a switch of the scope (H12)', () => {
  const tokyo: EventZoneState = {
    start: { chosen: { tzid: 'Asia/Tokyo' }, alone: true },
    end: { chosen: { tzid: 'Asia/Tokyo' }, alone: false },
    ruleClock: null,
    tookDefault: null,
  };
  const onBerlin = { placement: 'read_only' as const, clock: BERLIN, zone: 'Europe/Berlin' };
  const both = { start: { clock: BERLIN, keep: 'instants' as const }, end: { clock: BERLIN, keep: 'instants' as const } };
  const nineInBerlin = fieldsAt('2026-09-14T07:00:00.000Z', '2026-09-14T08:00:00.000Z', BERLIN);

  it('names the clock, the times right after it, then the pick that does not apply and why', () => {
    const say = (timesBack: boolean) =>
      zoneScopeAnnouncement({
        view: view(onBerlin, onBerlin, false, 'occurrence'),
        switched: { moves: both, unapplied: ['start', 'end'], state: tokyo },
        pickedIn: 'series',
        timesBack,
        allDay: false,
        fields: nineInBerlin,
        language: 'de',
        t: de,
      });
    // "dieser Uhr" never follows the zone that does not apply.
    expect(say(false)).toBe(
      'Zeitzone Beginn und Ende: Berlin. ' +
        'Die Zeiten stehen jetzt auf dieser Uhr: Montag, 14. September, 09:00 bis 10:00. ' +
        'Die gewählte Zeitzone Tokyo gilt hier nicht. ' +
        'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone.',
    );
    expect(say(true)).toBe(
      'Zeitzone Beginn und Ende: Berlin. ' +
        'Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher: Montag, 14. September, 09:00 bis 10:00. ' +
        'Die gewählte Zeitzone Tokyo gilt hier nicht. ' +
        'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone.',
    );
  });

  it('says both times put back where only one edge changed its clock, each on its own clock', () => {
    // The end keeps its own London; the answer moved it along with the start,
    // and dropping the answer put both back.
    const london = { kind: 'zone' as const, tzid: 'Europe/London' };
    const startOnly: EventZoneState = { ...tokyo, end: { chosen: null, alone: true } };
    expect(
      zoneScopeAnnouncement({
        view: view(onBerlin, { ...onBerlin, clock: london, zone: 'Europe/London' }, false, 'occurrence'),
        switched: { moves: { start: both.start }, unapplied: ['start'], state: startOnly },
        pickedIn: 'series',
        timesBack: true,
        allDay: false,
        fields: fieldsAt('2026-09-14T07:00:00.000Z', '2026-09-14T09:00:00.000Z', BERLIN, london),
        language: 'de',
        t: de,
      }),
    ).toBe(
      'Zeitzone Beginn: Berlin. ' +
        'Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher: ' +
        'Beginn Montag, 14. September, 09:00 (Berlin), Ende Montag, 14. September, 10:00 (London). ' +
        'Die gewählte Zeitzone Tokyo gilt hier nicht. ' +
        'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone.',
    );
  });

  it("names this device's clock where it is one of two", () => {
    // One occurrence with pickers: the start on no zone of its own, the end
    // on Tokyo; nothing changed clock, the answer was dropped.
    const sixteen = fieldsAt('2026-09-14T07:00:00.000Z', '2026-09-14T08:00:00.000Z', { kind: 'device' }, TOKYO);
    expect(
      zoneScopeAnnouncement({
        view: view({ clock: { kind: 'device' }, zone: null }, { clock: TOKYO, zone: 'Asia/Tokyo' }),
        switched: { moves: {}, unapplied: [], state: tokyo },
        pickedIn: 'series',
        timesBack: true,
        allDay: false,
        fields: sixteen,
        language: 'de',
        t: de,
      }),
    ).toMatch(
      /^Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher: Beginn .+ \(Uhr dieses Geräts\), Ende Montag, 14\. September, 17:00 \(Tokyo\)\.$/,
    );
  });

  it('says each edge on its own clock right after its line, the start alone or the end alone', () => {
    const london = { kind: 'zone' as const, tzid: 'Europe/London' };
    const twoClocks = fieldsAt('2026-09-14T07:00:00.000Z', '2026-09-14T09:00:00.000Z', BERLIN, london);
    const onLondon = { ...onBerlin, clock: london, zone: 'Europe/London' };
    const say = (moves: EdgeMoves) =>
      zoneScopeAnnouncement({
        view: view(onBerlin, onLondon, false, 'occurrence'),
        switched: { moves, unapplied: [], state: tokyo },
        pickedIn: 'series',
        timesBack: false,
        allDay: false,
        fields: twoClocks,
        language: 'de',
        t: de,
      });
    const toLondon = { clock: london, keep: 'instants' as const };
    expect(say({ start: both.start, end: toLondon })).toBe(
      'Zeitzone Beginn: Berlin. Die Startzeit steht jetzt auf dieser Uhr: Montag, 14. September, 09:00. ' +
        'Zeitzone Ende: London. Die Endzeit steht jetzt auf dieser Uhr: Montag, 14. September, 10:00.',
    );
    expect(say({ end: toLondon })).toBe(
      'Zeitzone Ende: London. Die Endzeit steht jetzt auf dieser Uhr: Montag, 14. September, 10:00.',
    );
  });

  it('says the days of an all-day form put back, and no clock', () => {
    const days: ClockFields = {
      startClock: { kind: 'device' },
      endClock: { kind: 'device' },
      start: { date: '2026-09-14', time: '20:00', at: null },
      end: { date: '2026-09-15', time: '21:00', at: null },
    };
    const say = (end: string) =>
      zoneScopeAnnouncement({
        view: view({ placement: 'none', clock: { kind: 'device' } }, { placement: 'none', clock: { kind: 'device' } }),
        switched: { moves: {}, unapplied: [], state: tokyo },
        pickedIn: 'series',
        timesBack: true,
        allDay: true,
        fields: { ...days, end: { ...days.end, date: end } },
        language: 'de',
        t: de,
      });
    expect(say('2026-09-15')).toBe(
      'Die Antworten zur Zeitzone gelten hier nicht; die Tage stehen wieder wie vorher: Montag, 14. September bis Dienstag, 15. September.',
    );
    expect(say('2026-09-14')).toBe(
      'Die Antworten zur Zeitzone gelten hier nicht; die Tage stehen wieder wie vorher: Montag, 14. September.',
    );
  });

  it('names a zone Aperio cannot read as the button does', () => {
    const custom = { placement: 'read_only' as const, clock: { kind: 'device' as const }, zone: 'Custom/Nowhere' };
    expect(
      zoneScopeAnnouncement({
        view: { ...view(custom, custom, false, 'occurrence'), kind: 'single' },
        switched: { moves: both, unapplied: [], state: tokyo },
        pickedIn: 'series',
        timesBack: false,
        allDay: false,
        fields: nineInBerlin,
        language: 'de',
        t: de,
      }),
    ).toMatch(
      /^Zeitzone Beginn und Ende: Custom\/Nowhere \(Aperio kann diese Zeitzone nicht lesen; die Zeiten stehen auf der Uhr dieses Geräts\)\. Die Zeiten stehen jetzt auf dieser Uhr: /,
    );
  });

  it('says the times without them where they name no instant', () => {
    // 02:30 does not exist in Berlin on 29 March 2026.
    const gap: ClockFields = {
      startClock: BERLIN,
      endClock: BERLIN,
      start: { date: '2026-03-29', time: '02:30', at: null },
      end: { date: '2026-03-29', time: '04:00', at: null },
    };
    const say = (moves: EdgeMoves, unapplied: ZoneEdge[], timesBack: boolean) =>
      zoneScopeAnnouncement({
        view: view(onBerlin, onBerlin, false, 'occurrence'),
        switched: { moves, unapplied, state: tokyo },
        pickedIn: 'series',
        timesBack,
        allDay: false,
        fields: gap,
        language: 'de',
        t: de,
      });
    expect(say(both, [], false)).toBe(
      'Zeitzone Beginn und Ende: Berlin. Die Zeiten stehen jetzt auf dieser Uhr.',
    );
    expect(say(both, [], true)).toBe(
      'Zeitzone Beginn und Ende: Berlin. ' +
        'Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher.',
    );
    expect(say({ start: both.start }, [], false)).toBe(
      'Zeitzone Beginn: Berlin. Die Uhrzeit steht jetzt auf dieser Uhr.',
    );
    // On two clocks too: no time is said where one names no instant.
    expect(
      zoneScopeAnnouncement({
        view: view(onBerlin, { ...onBerlin, clock: TOKYO, zone: 'Asia/Tokyo' }),
        switched: { moves: {}, unapplied: [], state: tokyo },
        pickedIn: 'series',
        timesBack: true,
        allDay: false,
        fields: { ...gap, endClock: TOKYO, end: { date: '2026-03-29', time: '12:00', at: null } },
        language: 'de',
        t: de,
      }),
    ).toBe('Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher.');
  });

  it('names the series zone this device cannot use, as the line beside it does, and UTC once', () => {
    // From one occurrence to the whole series on Kyiv: both fields onto UTC.
    const utc = { kind: 'zone' as const, tzid: null };
    const kyiv = { clock: utc, zone: 'Europe/Kyiv', unusable: 'Europe/Kyiv' };
    const toUtc = { clock: utc, keep: 'instants' as const };
    expect(
      zoneScopeAnnouncement({
        view: view(kyiv, kyiv),
        switched: { moves: { start: toUtc, end: toUtc }, unapplied: [], state: tokyo },
        pickedIn: 'single',
        timesBack: false,
        allDay: false,
        fields: fieldsAt('2026-09-14T07:00:00.000Z', '2026-09-14T08:00:00.000Z', utc),
        language: 'de',
        t: de,
      }),
    ).toBe(
      'Zeitzone Beginn und Ende: Kyiv. ' +
        'Dieses Gerät kann die Zeitzone Kyiv nicht verwenden; die Zeiten stehen in UTC. ' +
        'Die Zeiten stehen jetzt auf dieser Uhr: Montag, 14. September, 07:00 bis 08:00.',
    );
  });

  it('names an end on a zone of its own by that zone where the series stands on UTC', () => {
    const utc = { kind: 'zone' as const, tzid: null };
    const kyiv = { clock: utc, zone: 'Europe/Kyiv', unusable: 'Europe/Kyiv' };
    // The core names the series' zone at both edges (`unusable`); the end's
    // own zone is its zone in effect.
    const london = { ...kyiv, zone: 'Europe/London' };
    const toUtc = { clock: utc, keep: 'instants' as const };
    expect(
      zoneScopeAnnouncement({
        view: view(kyiv, london),
        switched: { moves: { start: toUtc, end: toUtc }, unapplied: [], state: { ...tokyo, end: { chosen: null, alone: true } } },
        pickedIn: 'single',
        timesBack: false,
        allDay: false,
        fields: fieldsAt('2026-09-14T07:00:00.000Z', '2026-09-14T08:00:00.000Z', utc),
        language: 'de',
        t: de,
      }),
    ).toBe(
      'Zeitzone Beginn: Kyiv. Zeitzone Ende: London. ' +
        'Dieses Gerät kann die Zeitzone Kyiv nicht verwenden; die Zeiten stehen in UTC. ' +
        'Die Zeiten stehen jetzt auf dieser Uhr: Montag, 14. September, 07:00 bis 08:00.',
    );
  });

  it('says why at one occurrence, and the pick of no zone as the list showed it there', () => {
    const noZone: EventZoneState = { ...tokyo, start: { chosen: { tzid: null }, alone: true } };
    // From the whole series, the only way to one occurrence that reads its
    // zone: the row of no zone was UTC there (T2).
    expect(
      zoneScopeAnnouncement({
        view: view(onBerlin, { ...onBerlin, clock: TOKYO, zone: 'Asia/Tokyo' }, false, 'occurrence'),
        switched: { moves: { start: both.start }, unapplied: ['start'], state: noZone },
        pickedIn: 'series',
        timesBack: false,
        allDay: false,
        fields: fieldsAt('2026-09-14T07:00:00.000Z', '2026-09-14T08:00:00.000Z', BERLIN, TOKYO),
        language: 'de',
        t: de,
      }),
    ).toBe(
      'Zeitzone Beginn: Berlin. Die Startzeit steht jetzt auf dieser Uhr: Montag, 14. September, 09:00. ' +
        'Die gewählte Zeitzone UTC gilt hier nicht. ' +
        'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone.',
    );
    // One occurrence back in its own calendar, after pickers in another
    // (2c): the row of no zone was the device's clock there (E10).
    expect(
      zoneScopeAnnouncement({
        view: view(onBerlin, onBerlin, false, 'occurrence'),
        switched: {
          moves: both,
          unapplied: ['start', 'end'],
          state: { ...noZone, end: { chosen: { tzid: null }, alone: false } },
        },
        pickedIn: 'single',
        timesBack: false,
        allDay: false,
        fields: nineInBerlin,
        language: 'de',
        t: de,
      }),
    ).toBe(
      'Zeitzone Beginn und Ende: Berlin. ' +
        'Die Zeiten stehen jetzt auf dieser Uhr: Montag, 14. September, 09:00 bis 10:00. ' +
        'Die Wahl „Keine eigene Zeitzone (Uhr dieses Geräts)“ gilt hier nicht. ' +
        'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone.',
    );
  });

  it('says times put back where no clock changed, and nothing where nothing did', () => {
    const picker = view({ clock: BERLIN, zone: 'Europe/Berlin' }, { clock: BERLIN, zone: 'Europe/Berlin' });
    const ask = (timesBack: boolean) =>
      zoneScopeAnnouncement({
        view: picker,
        switched: { moves: {}, unapplied: [], state: tokyo },
        pickedIn: 'series',
        timesBack,
        allDay: false,
        fields: nineInBerlin,
        language: 'de',
        t: de,
      });
    expect(ask(true)).toBe(
      'Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher: Montag, 14. September, 09:00 bis 10:00.',
    );
    expect(ask(false)).toBeNull();
  });

  it('speaks English too', () => {
    expect(
      zoneScopeAnnouncement({
        view: view(onBerlin, onBerlin, false, 'occurrence'),
        switched: { moves: both, unapplied: ['start', 'end'], state: tokyo },
        pickedIn: 'series',
        timesBack: false,
        allDay: false,
        fields: nineInBerlin,
        language: 'en',
        t: en,
      }),
    ).toMatch(/^Start and end time zone: Berlin\. The times are now on this clock: .*\. The chosen time zone Tokyo does not apply here\. This calendar stores no time zone of its own for a single occurrence\.$/);
  });
});

describe('the repeat sentence (H2)', () => {
  it('says the clock the core names, and only the start where the end stands on another', () => {
    const utc = fieldsAt('2026-09-14T13:00:00.000Z', '2026-09-14T14:00:00.000Z', { kind: 'zone', tzid: null });
    expect(repeatClockSentence('utc', utc, 'de', de)).toBe(
      'Zeitzone Beginn: UTC. Die Zeiten stehen jetzt auf dieser Uhr: Montag, 14. September, 13:00 bis 14:00.',
    );
    expect(repeatClockSentence(null, utc, 'de', de)).toBeNull();
    const twoClocks = fieldsAt('2026-09-14T13:00:00.000Z', '2026-09-14T14:00:00.000Z', { kind: 'zone', tzid: null }, TOKYO);
    expect(repeatClockSentence('utc', twoClocks, 'de', de)).toBe(
      'Zeitzone Beginn: UTC. Die Startzeit steht jetzt auf dieser Uhr: Montag, 14. September, 13:00.',
    );
    const device = fieldsAt('2026-09-14T13:00:00.000Z', '2026-09-14T14:00:00.000Z', { kind: 'device' });
    expect(repeatClockSentence('device', device, 'de', de)).toMatch(
      /^Keine Wiederholung\. Die Zeiten stehen jetzt auf der Uhr dieses Geräts: /,
    );
  });

  it('says only the start moved where its time names no instant and the end stands on another clock', () => {
    const half = (start: ClockFields['startClock']): ClockFields => ({
      ...fieldsAt('2026-09-14T13:00:00.000Z', '2026-09-14T14:00:00.000Z', start, TOKYO),
      start: { date: '2026-09-14', time: '', at: null },
    });
    expect(repeatClockSentence('utc', half({ kind: 'zone', tzid: null }), 'de', de)).toBe(
      'Zeitzone Beginn: UTC. Die Startzeit steht jetzt auf dieser Uhr.',
    );
    expect(repeatClockSentence('device', half({ kind: 'device' }), 'de', de)).toBe(
      'Keine Wiederholung. Die Startzeit steht jetzt auf der Uhr dieses Geräts.',
    );
  });
});

describe('the question when the new zone waits at the save (H10)', () => {
  it('asks without the new zone and names the zone the series stays on', () => {
    // Both statements are reasons, so a merged question keeps them.
    expect(keepRuleZoneQuestion('Europe/Berlin', de)).toEqual({
      title: 'Ohne neue Zeitzone speichern?',
      message:
        'Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn gespeichert ist. Ohne sie bleibt die Serie auf Berlin. Ohne neue Zeitzone speichern?',
      confirm: 'Ja',
      cancel: 'Nein',
      reasons: [
        'Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn gespeichert ist.',
        'Ohne sie bleibt die Serie auf Berlin.',
      ],
      ask: 'Ohne neue Zeitzone speichern?',
    });
    // Asked over a calendar that cannot store the new start zone, keeping
    // cures, it says that instead: the new zone will not apply here once the
    // start is saved, and „Ohne sie“ still means it.
    const notStorable = { reason: 'not_storable', edge: 'start', zone: 'Asia/Tokyo' } as const;
    expect(keepRuleZoneQuestion('Europe/Berlin', de, notStorable).message).toBe(
      'Dieser Kalender kann die Zeitzone Tokyo nicht speichern. Ohne sie bleibt die Serie auf Berlin. Ohne neue Zeitzone speichern?',
    );
    expect(keepRuleZoneQuestion('Europe/Berlin', en, notStorable).message).toBe(
      'This calendar cannot store the time zone Tokyo. Without it, the series stays on Berlin. Save without the new time zone?',
    );
    // Any other refusal keeps the wait's why: a zone this device cannot use
    // can apply once the start is saved, and a refusal of the end or of no
    // zone is not the new zone's, so „Ohne sie“ would point at another.
    const waits =
      'Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn gespeichert ist. Ohne sie bleibt die Serie auf Berlin. Ohne neue Zeitzone speichern?';
    for (const refusal of [
      { reason: 'keeps_zone', edge: 'start' },
      { reason: 'end_zone' },
      { reason: 'unusable', zone: 'Asia/Tokyo' },
      { reason: 'not_storable', edge: 'end', zone: 'America/New_York' },
    ] as const) {
      expect(keepRuleZoneQuestion('Europe/Berlin', de, refusal).message, refusal.reason).toBe(waits);
    }
  });

  it('says why nothing saves where keeping the series\' zone is refused too', () => {
    const step = { ruleZone: 'Europe/Berlin', undo: 'start' } as const;
    expect(keepRuleZoneRefusedText({ ...step, refusal: { reason: 'unusable', zone: 'Europe/Berlin' } }, de)).toBe(
      'Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn gespeichert ist. Auf Berlin lässt er sich nicht speichern: dieses Gerät kann diese Zeitzone nicht verwenden. Setze zuerst den Beginn zurück.',
    );
    // What the calendar cannot store is said by name, not by a pronoun that
    // reads as the new zone.
    const notStorable = { reason: 'not_storable', edge: 'start', zone: 'Europe/Berlin' } as const;
    expect(keepRuleZoneRefusedText({ ...step, refusal: notStorable }, de)).toMatch(
      /Auf Berlin lässt er sich nicht speichern: dieser Kalender kann diese Zeitzone nicht speichern\./,
    );
    // An end that stands on another zone is named.
    const atTheEnd = { reason: 'not_storable', edge: 'end', zone: 'America/New_York' } as const;
    expect(keepRuleZoneRefusedText({ ...step, refusal: atTheEnd }, de)).toMatch(
      /Auf Berlin lässt er sich nicht speichern: dieser Kalender kann die Zeitzone New York des Endes nicht speichern\./,
    );
    expect(keepRuleZoneRefusedText({ ...step, refusal: { ...atTheEnd, zone: 'Europe/Berlin' } }, de)).toMatch(
      /dieser Kalender kann diese Zeitzone nicht speichern\./,
    );
    expect(
      keepRuleZoneRefusedText({ ...step, ruleZone: null, refusal: { reason: 'keeps_zone', edge: 'start' } }, de),
    ).toMatch(/Auf UTC lässt er sich nicht speichern: dieser Kalender kann einem Termin seine Zeitzone nicht nehmen\./);
    expect(keepRuleZoneRefusedText({ ...step, refusal: { reason: 'end_zone' } }, de)).toMatch(
      /dieser Kalender behält für das Ende keine eigene Zeitzone\./,
    );
    // A series that opened all-day waits whatever its start says: the way
    // out is all-day back on, or another calendar.
    expect(keepRuleZoneRefusedText({ ...step, undo: 'allDay', refusal: notStorable }, de)).toMatch(
      /nicht speichern\. Schalte „Ganztägig“ wieder ein oder wähle einen anderen Kalender\.$/,
    );
  });
});
