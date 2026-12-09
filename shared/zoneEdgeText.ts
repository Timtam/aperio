// What the editors say about the zone of each edge (DESIGN-event-time-zone.md,
// Stufe 2, T12): „Zeitzone Beginn“ and „Zeitzone Ende“, the announcement after
// a pick with the edge that followed it (E9), what a pick that does nothing
// says, the sentences after the end time, the read-only lines, why a save is
// refused, the sentence after the repeat switched the clock (H2) and the
// question when the series' new zone must wait at the save (H10). Every
// verdict is the core's (`eventZoneForm.ts`); these are only its words, the
// same on both editors.
//
// Times are said from the fields' own dates and times, on the clock each
// edge stands on, so a zone this device's `Intl` refuses still says its own
// times (H5).

import { fieldInstant, sameFieldClock, type ClockField, type ClockFields } from './clockFields';
import type { EdgeClock } from './generated/EdgeClock';
import type { EdgeMoves } from './generated/EdgeMoves';
import type { EventZoneView } from './generated/EventZoneView';
import type { RepeatClock } from './generated/RepeatClock';
import type { ZoneEdge } from './generated/ZoneEdge';
import type { ZoneSaveRefusal } from './generated/ZoneSaveRefusal';
import type { ZoneWait } from './generated/ZoneWait';
import type { ClockChangeRefusal } from './seriesClock';
import type { Question } from './saveAnyway';
import { clockFieldGaps, zoneCityName, type ZoneSentence } from './zoneFormText';
import { daysOn, keepRefusedWhy, refusalText } from './zoneQuestion';

type Translate = (key: string, vars?: Record<string, unknown>) => string;

/** „Zeitzone Beginn“, „Zeitzone Ende“ (T12): the button's name, the
 *  picker's title, the label of its sentences. */
export function edgeTitle(edge: ZoneEdge, t: Translate): string {
  return t(`dialogs.event.zone.${edge}Title`);
}

/** The button of an edge: „Zeitzone Beginn: Berlin, Europa, UTC+01:00“.
 *  `entry` is `zoneChoiceEntry` of the zone in effect there. */
export function edgeButtonLabel(edge: ZoneEdge, entry: string, t: Translate): string {
  return t(`dialogs.event.zone.${edge}Button`, { entry });
}

/** The moment a field shows, its date and time read as UTC so Intl says
 *  them as typed; `null` while it is not a date and a time of day. */
function shownMoment(field: ClockField): Date | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(field.date) || !/^\d{2}:\d{2}$/.test(field.time)) return null;
  const at = new Date(`${field.date}T${field.time}:00Z`);
  return Number.isNaN(at.getTime()) ? null : at;
}

function dayText(at: Date, language: string): string {
  return new Intl.DateTimeFormat(language, {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    timeZone: 'UTC',
  }).format(at);
}

function timeText(at: Date, language: string): string {
  return new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit', timeZone: 'UTC' }).format(at);
}

/** One field as a sentence says it, on its own clock: „Montag, 14.
 *  September, 09:00“; `null` while it names no instant on its clock (a time
 *  the clock skips says so itself). */
export function edgeTimeText(fields: ClockFields, edge: ZoneEdge, language: string): string | null {
  const field = edge === 'start' ? fields.start : fields.end;
  const clock = edge === 'start' ? fields.startClock : fields.endClock;
  if (fieldInstant(field, clock).kind !== 'at') return null;
  const at = shownMoment(field);
  return at === null ? null : `${dayText(at, language)}, ${timeText(at, language)}`;
}

/** Both fields as a sentence says them, each on its own clock: „Montag, 14.
 *  September, 09:00 bis 10:00“, the end's day named only where it is another;
 *  `null` while either names no instant. */
export function edgesRangeText(fields: ClockFields, language: string, t: Translate): string | null {
  const start = edgeTimeText(fields, 'start', language);
  const end = edgeTimeText(fields, 'end', language);
  if (start === null || end === null) return null;
  const endText = fields.end.date === fields.start.date ? timeText(shownMoment(fields.end)!, language) : end;
  return t('views.timeRange', { start, end: endText });
}

/**
 * What is said once a pick went through, as ONE string, so a screen reader
 * hears it whole: the edge and its clock, the edge that followed it (E9),
 * and what the fields did.
 * - „Zeitzone Beginn: New York. Zeitzone Ende ebenfalls New York. Die
 *   Uhrzeiten bleiben wie getippt und gelten jetzt auf dieser Uhr: Montag,
 *   14. September, 09:00 bis 10:00.“ (a new event keeps its typed times);
 * - „… Die Serie beginnt zum selben Zeitpunkt: … auf dieser Uhr.“ (something
 *   stored keeps its instant; „Der Termin“ for a single);
 * - an edge that moved alone names only its own time;
 * - „… Die Serie beginnt jetzt am … auf dieser Uhr.“ where the weekday
 *   question's answer moved the start (`startMoved`, `ZoneApplied`'s), and
 *   „Wiederholt sich jeden Dienstag.“ where it rewrote the rule
 *   (`rewritten`).
 *
 * `subject` is what the fields hold: a series' own start, or one event
 * („Der Termin“): a single, an occurrence, and also a whole series opened
 * from an occurrence, whose fields hold that occurrence.
 *
 * `clock` is the clock the picked edge stands on after the pick (the core's
 * view), `fields` the fields after the pick and its answer.
 */
export function zonePickAnnouncement(args: {
  edge: ZoneEdge;
  subject: 'series' | 'event';
  clock: EdgeClock;
  follower: ZoneEdge | null;
  moves: EdgeMoves;
  fields: ClockFields;
  startMoved: boolean;
  rewritten: string | null;
  language: string;
  t: Translate;
}): string {
  const { edge, subject, follower, moves, fields, language, t } = args;
  const clock = edgeClockName(args.clock, t);
  const parts = [t('dialogs.event.zone.announce.picked', { edge: edgeTitle(edge, t), clock })];
  if (follower !== null) {
    parts.push(
      args.clock.kind === 'device'
        ? t('dialogs.event.zone.announce.followedNoOwnZone', { edge: edgeTitle(follower, t) })
        : t('dialogs.event.zone.announce.followed', { edge: edgeTitle(follower, t), clock }),
    );
  }
  const moved = movedText(args.startMoved, subject, moves, fields, language, t);
  if (moved !== null) parts.push(moved);
  // The rule's days from the start's day on its own clock.
  if (args.rewritten !== null && edgeTimeText(fields, 'start', language) !== null) {
    const days = daysOn(args.rewritten, fields.start.date, language, t);
    parts.push(closed(t('dialogs.event.zone.announce.repeats', { days })));
  }
  return parts.join(' ');
}

/** The clock an edge stands on as the words name it: a zone's city, „UTC“,
 *  and the device's clock as the row without a zone says it (E10). */
export function edgeClockName(clock: EdgeClock, t: Translate): string {
  return clock.kind === 'device' ? t('dialogs.seriesTimeZone.noOwnZone') : zoneCityName(clock.tzid);
}

function movedText(
  startMoved: boolean,
  subject: 'series' | 'event',
  moves: EdgeMoves,
  fields: ClockFields,
  language: string,
  t: Translate,
): string | null {
  const key = (name: string) => `dialogs.event.zone.announce.${name}`;
  if (startMoved) {
    const start = edgeTimeText(fields, 'start', language);
    if (start !== null) return t(key(subject === 'series' ? 'startMoved' : 'startMovedEvent'), { start });
  }
  const { start, end } = moves;
  if (start !== undefined && end !== undefined) {
    const times = edgesRangeText(fields, language, t);
    if (start.keep === 'wall_times' || end.keep === 'wall_times' || times === null) {
      return times === null ? t(key('typedNoTimes')) : t(key('typed'), { times });
    }
    return t(key(subject === 'series' ? 'sameInstantSeries' : 'sameInstantEvent'), { times });
  }
  const alone: ZoneEdge | null = start !== undefined ? 'start' : end !== undefined ? 'end' : null;
  if (alone === null) return null;
  const move = (alone === 'start' ? start : end)!;
  const time = edgeTimeText(fields, alone, language);
  if (move.keep === 'wall_times' || time === null) {
    return time === null
      ? t(key('typedEdgeNoTime'))
      : t(key(alone === 'start' ? 'typedStart' : 'typedEnd'), { time });
  }
  return t(key(alone === 'start' ? 'sameInstantStart' : 'sameInstantEnd'), { time });
}

/** A sentence whose last word is a day of the month keeps one period. */
function closed(sentence: string): string {
  return sentence.replace(/\.\.$/, '.');
}

/** „Zeitzone Beginn nicht geändert: Berlin, Europa, UTC+01:00“: the zone in
 *  effect chosen again, or „Zeitzone nicht ändern“ at a pick's question. */
export function edgeUnchangedAnnouncement(edge: ZoneEdge, entry: string, t: Translate): string {
  return t('dialogs.event.zone.announce.unchanged', { edge: edgeTitle(edge, t), entry });
}

/** „Zeitzone Beginn nicht geändert: {Grund}.“: no answer of the weekday
 *  question can be written (20a), and the zone stays. */
export function edgeRefusedAnnouncement(
  edge: ZoneEdge,
  reason: ClockChangeRefusal,
  zone: string | null,
  t: Translate,
): string {
  return t('dialogs.event.zone.announce.refused', { edge: edgeTitle(edge, t), reason: refusalText(reason, zone, t) });
}

/** Why a pick waits (138a): „Zeitzone Beginn nicht geändert: Speichere
 *  zuerst den geänderten Beginn, dann wähle die Zeitzone.“ */
export function edgeWaitAnnouncement(edge: ZoneEdge, wait: ZoneWait, t: Translate): string {
  return t(`dialogs.event.zone.announce.${wait === 'start' ? 'saveStartFirst' : 'validTimesFirst'}`, {
    edge: edgeTitle(edge, t),
  });
}

/**
 * The sentences after the end time, each its own read-only field: a zone this
 * device cannot use, once (26a); a zone the target calendar cannot store, once
 * per zone, labelled with the edges that carry it (139a, E4); and an end of
 * its own the calendar does not keep (T4). A new series on UTC because the
 * calendar cannot store the device's zone is asked at the save instead (22a).
 */
export function edgeZoneSentences(view: EventZoneView, t: Translate): ZoneSentence[] {
  const sentences: ZoneSentence[] = [];
  const label = (edges: ZoneEdge[]) =>
    edges.length === 2 ? t('dialogs.event.zone.bothTitle') : edgeTitle(edges[0], t);
  const byZone = (pick: (edge: ZoneEdge) => string | null) => {
    const zones = new Map<string, ZoneEdge[]>();
    for (const edge of ['start', 'end'] as const) {
      const zone = pick(edge);
      if (zone !== null) zones.set(zone, [...(zones.get(zone) ?? []), edge]);
    }
    return zones;
  };
  for (const [zone, edges] of byZone((edge) => view[edge].unusable)) {
    sentences.push({ label: label(edges), value: t('dialogs.event.zone.unusable', { clock: zoneCityName(zone) }) });
  }
  for (const [zone, edges] of byZone((edge) => view[edge].notStorable)) {
    sentences.push({
      label: label(edges),
      value: t('dialogs.event.zone.notStorable', { clock: zoneCityName(zone) }),
    });
  }
  if (view.endZoneRefused) {
    sentences.push({ label: edgeTitle('end', t), value: t('dialogs.event.zone.endZoneRefused') });
  }
  return sentences;
}

/** An edge shown to read only (H1, H4, H6, 21a): its title and the zone in
 *  effect; for "Dieses und alle folgenden" with where it can be changed. */
export function edgeReadOnlyLine(edge: ZoneEdge, entry: string, following: boolean, t: Translate): ZoneSentence {
  return {
    label: edgeTitle(edge, t),
    value: following ? t('dialogs.event.zone.following', { clock: entry }) : entry,
  };
}

/**
 * Why a save is refused for the zones, worded, or `null`: a typed start or
 * end the clock skips first (the shell's own check), then the core's verdict
 * (`SavedZones.refusal`): a zone this device cannot use where times or the
 * rule changed (26a), a zone the calendar cannot store (139a, E4), an end of
 * its own it does not keep (T4), a zone it cannot take away (H3).
 */
export function zoneSaveRefusalText(args: {
  fields: ClockFields;
  refusal: ZoneSaveRefusal | undefined;
  language: string;
  t: Translate;
}): string | null {
  const { fields, refusal, language, t } = args;
  const gaps = clockFieldGaps(fields, language, t);
  if (gaps.start !== null) return gaps.start;
  if (gaps.end !== null) return gaps.end;
  if (refusal === undefined) return null;
  switch (refusal.reason) {
    case 'unusable':
      return t('dialogs.event.zone.unusableSave', { clock: zoneCityName(refusal.zone) });
    case 'not_storable':
      return t('dialogs.event.zone.notStorable', { clock: zoneCityName(refusal.zone) });
    case 'end_zone':
      return t('dialogs.event.zone.endZoneRefused');
    case 'keeps_zone':
      return t('dialogs.event.zone.keepsZoneSave', { edge: edgeTitle(refusal.edge, t) });
  }
}

/**
 * Why a save refuses where the new start zone waits for the moved start
 * (138a) and keeping the series' zone instead would be refused too (the
 * save step's `keepRefused`): „Die neue Zeitzone Beginn kann erst gelten,
 * wenn der geänderte Beginn gespeichert ist. Auf Berlin lässt er sich nicht
 * speichern: dieser Kalender kann diese Zeitzone nicht speichern. Setze
 * zuerst den Beginn zurück.“ For a series that opened all-day (`undo`
 * `'allDay'`) the way out is „Schalte „Ganztägig“ wieder ein oder wähle
 * einen anderen Kalender.“ `ruleZone` is the zone the series would stay on.
 */
export function keepRuleZoneRefusedText(
  step: { refusal: ZoneSaveRefusal; ruleZone: string | null; undo: 'start' | 'allDay' },
  t: Translate,
): string {
  const key = (name: string) => `dialogs.event.zone.keepRuleZone.${name}`;
  return [
    t(key('reason')),
    t(key('refused'), { clock: zoneCityName(step.ruleZone), why: keepRefusedWhy(step.refusal, step.ruleZone, t) }),
    t(key(step.undo === 'allDay' ? 'undoAllDay' : 'undo')),
  ].join(' ');
}

/**
 * What is said once the repeat switched the start's clock between this
 * device's and UTC (H2; the core's `repeatClock`, said on the desktop when
 * the field is left, on the phone once its choice closes): „Keine
 * Wiederholung. Die Zeiten stehen jetzt auf der Uhr dieses Geräts: …“ and
 * „Zeitzone Beginn: UTC. Die Zeiten stehen jetzt auf dieser Uhr: …“. Where
 * the end stands on another clock, only the start's time is said. `null`
 * where the core names nothing.
 */
export function repeatClockSentence(
  repeatClock: RepeatClock | null,
  fields: ClockFields,
  language: string,
  t: Translate,
): string | null {
  if (repeatClock === null) return null;
  const oneClock = sameFieldClock(fields.startClock, fields.endClock);
  const key = (name: string) => `dialogs.event.zone.${name}`;
  if (oneClock) {
    const times = edgesRangeText(fields, language, t);
    if (repeatClock === 'device') {
      return times === null ? t(key('repeatOffTyped')) : t(key('repeatOff'), { times });
    }
    return times === null
      ? t(key('repeatOnStartTyped'), { clock: 'UTC' })
      : t(key('repeatOnStart'), { clock: 'UTC', times });
  }
  const time = edgeTimeText(fields, 'start', language);
  if (repeatClock === 'device') {
    return time === null ? t(key('repeatOffStartTyped')) : t(key('repeatOffStart'), { time });
  }
  return time === null
    ? t(key('repeatOnStartOnlyTyped'), { clock: 'UTC' })
    : t(key('repeatOnStartOnly'), { clock: 'UTC', time });
}

/**
 * The question at the save when the series' new zone must wait (H10, 138a):
 * „Ohne neue Zeitzone speichern?“ with why, and that the series stays on its
 * zone. „Ja“ puts the start back and saves (`keepRuleZoneStep`); „Nein“
 * returns to the form, with the focus on „Zeitzone Beginn“. `ruleZone` is
 * the zone the series stays on (`null` for UTC). Where this calendar cannot
 * store the new start zone (the wait step's `refusal`, `not_storable` at the
 * start), that is the why: „Dieser Kalender kann die Zeitzone Tokyo nicht
 * speichern.“, and „Ohne sie“ still means that zone. Any other refusal keeps
 * the wait's why: a zone this device cannot use can apply once the start is
 * saved, and a refusal of the end or of no zone is not the new zone's, so
 * „Ohne sie“ would point at another. Both statements are reasons, so a
 * question merged with it (`oneQuestion`) keeps them.
 */
export function keepRuleZoneQuestion(
  ruleZone: string | null,
  t: Translate,
  refusal: ZoneSaveRefusal | null = null,
): Question & { cancel: string } {
  const key = (name: string) => `dialogs.event.zone.keepRuleZone.${name}`;
  const why =
    refusal?.reason === 'not_storable' && refusal.edge === 'start'
      ? t(key('notStorable'), { clock: zoneCityName(refusal.zone) })
      : t(key('reason'));
  const reasons = [why, t(key('stays'), { clock: zoneCityName(ruleZone) })];
  const ask = t('dialogs.event.zone.keepRuleZone.ask');
  return {
    title: t('dialogs.event.zone.keepRuleZone.title'),
    message: [...reasons, ask].join(' '),
    confirm: t('dialogs.event.zone.keepRuleZone.yes'),
    cancel: t('dialogs.event.zone.keepRuleZone.no'),
    reasons,
    ask,
  };
}
