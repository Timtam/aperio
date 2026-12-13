// What the editors say about the clocks their fields stand on — stage 12 of
// DESIGN-series-time-zone.md, "Beschriftung, Hinweis und was man hört": the
// field labels that name the clock, the line with the times on this device
// and the gap message. The same on both editors. What they say of each edge's
// zone is `zoneEdgeText.ts` (DESIGN-event-time-zone.md, stage 2).
//
// Pure: the editors pass the device's zone (`deviceZoneName()`), their
// language and their translations.

import {
  fieldInstant,
  sameClockAsDevice,
  type ClockFieldKey,
  type ClockFields,
  type FieldClock,
  type FieldInstant,
} from './clockFields';
import { zoneUsableHere } from './recurrence';
import { canonicalZone, seriesClockZone } from './seriesClock';
import { listedZoneLabels } from './zoneList';

type Translate = (key: string, vars?: Record<string, unknown>) => string;

/** A sentence the editor shows as its own read-only field (`ReadOnlyText` on
 *  the desktop, a text with its own swipe stop on the phone). */
export interface ZoneSentence {
  /** What it is about, read first. */
  label: string;
  value: string;
}

/**
 * A zone as the labels and sentences name it: its city („New York“), "UTC"
 * for a series on UTC or on a name tzdata does not know (the core reads it as
 * UTC), and the canonical name for a zone outside the list („EST5EDT“).
 */
export function zoneCityName(zone: string | null | undefined): string {
  const named = seriesClockZone(zone);
  if (named === null) return 'UTC';
  const canonical = canonicalZone(named) ?? named;
  return listedZoneLabels().find((label) => label.zone === canonical)?.city ?? canonical;
}

/**
 * The name of the clock the fields stand on, for their labels: `null` where
 * it reads every instant as the device does (`sameClockAsDevice`), so the
 * labels stay as they are; else the city or "UTC". `Asia/Calcutta` on the
 * device and a series on Kolkata are one clock.
 */
export function fieldClockName(clock: FieldClock, deviceZone: string | null): string | null {
  if (clock.kind === 'device' || sameClockAsDevice(clock, deviceZone)) return null;
  return zoneCityName(clock.tzid);
}

/**
 * The name of the clock a repeat's end field reads and spells its day on, for
 * its label („Ende-Datum (New York)“): the zone the rule is saved with
 * (`zoneToSave`, `null` for UTC), which the views and the providers read its
 * end on (DESIGN-series-time-zone.md, stage 12, part 3). That is the series'
 * zone also where the form's other fields stand on another clock ("Nur
 * dieser Termin" on the occurrence's, on the phone until 2g-3e the scope
 * chosen in the form on the device's) or on UTC (a zone this device cannot
 * use): a `…T235959Z` end means another day on another clock, so the field
 * names its own. `null` where that clock is the device's, and for a series
 * of days, whose end is a date.
 */
export function seriesEndClockName(
  zone: string | null,
  allDay: boolean,
  deviceZone: string | null,
): string | null {
  return allDay ? null : fieldClockName({ kind: 'zone', tzid: zone }, deviceZone);
}

/** A date or time field's label, naming the clock where it is not the
 *  device's: „Startzeit (New York)“. */
export function clockFieldLabel(
  key: ClockFieldKey,
  clock: FieldClock,
  deviceZone: string | null,
  t: Translate,
): string {
  const name = fieldClockName(clock, deviceZone);
  return name === null
    ? t(`dialogs.event.fields.${key}`)
    : t(`dialogs.event.fields.${key}WithClock`, { clock: name });
}

/** The `timeZone` an Intl formatter can take for `zone`: the zone's own name
 *  where this runtime can use it, "UTC" for a series on UTC, and the
 *  runtime's own zone (`undefined`) for a name it refuses. */
export function clockIntlZone(zone: string | null): string | undefined {
  const named = seriesClockZone(zone);
  if (named === null) return 'UTC';
  return zoneUsableHere(named) ? named : undefined;
}

/** A `YYYY-MM-DD` day of `at` on `timeZone`. */
function dayOn(at: Date, timeZone: string | undefined): string {
  return new Intl.DateTimeFormat('en-CA', {
    timeZone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(at);
}

/**
 * Two instants on a clock, as a sentence says them: „Montag, 14. September,
 * 15:00 bis 16:00“, the end's day named only where it is another.
 * `timeZone` is an Intl zone, or `undefined` for the runtime's own.
 */
export function clockRangeText(
  start: string,
  end: string,
  language: string,
  timeZone: string | undefined,
  t: Translate,
): string {
  const day = new Intl.DateTimeFormat(language, { weekday: 'long', day: 'numeric', month: 'long', timeZone });
  const time = new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit', timeZone });
  const from = new Date(start);
  const to = new Date(end);
  const startText = `${day.format(from)}, ${time.format(from)}`;
  const endText =
    dayOn(from, timeZone) === dayOn(to, timeZone) ? time.format(to) : `${day.format(to)}, ${time.format(to)}`;
  return t('views.timeRange', { start: startText, end: endText });
}

/** The `timeZone` an Intl formatter takes for the device: the name it
 *  reports, or the runtime's own zone where it reports none it can use. */
function deviceFormatterZone(deviceZone: string | null): string | undefined {
  return deviceZone !== null && zoneUsableHere(deviceZone) ? deviceZone : undefined;
}

/** The device's clock as the hint names it; `null` for a device that
 *  reports no zone, or one tzdata does not know. */
function deviceClockName(deviceZone: string | null): string | null {
  if (deviceZone === null || canonicalZone(deviceZone) === null) return null;
  return zoneCityName(deviceZone);
}

/** The instants the fields name, each read on its own clock, or `null` where
 *  either names none. */
function fieldInstants(fields: ClockFields): { start: string; end: string } | null {
  const start = fieldInstant(fields.start, fields.startClock);
  const end = fieldInstant(fields.end, fields.endClock);
  return start.kind === 'at' && end.kind === 'at' ? { start: start.at, end: end.at } : null;
}

/**
 * The hint after the end time where either field stands on another clock
 * than the device's: label „Auf diesem Gerät (Berlin)“, value „Montag, 14.
 * September, 15:00 bis 16:00“. `null` where both clocks agree with the
 * device's, and while the fields name no instant (a time a clock skips says
 * so itself).
 */
export function deviceHint(
  fields: ClockFields,
  deviceZone: string | null,
  language: string,
  t: Translate,
): ZoneSentence | null {
  if (
    fieldClockName(fields.startClock, deviceZone) === null &&
    fieldClockName(fields.endClock, deviceZone) === null
  ) {
    return null;
  }
  const at = fieldInstants(fields);
  if (at === null) return null;
  const name = deviceClockName(deviceZone);
  return {
    label:
      name === null
        ? t('dialogs.event.zone.deviceHintLabelPlain')
        : t('dialogs.event.zone.deviceHintLabel', { clock: name }),
    value: clockRangeText(at.start, at.end, language, deviceFormatterZone(deviceZone), t),
  };
}

/** The message for a typed time the clock skips: „02:30 gibt es am 29. März
 *  2026 in Berlin nicht: Die Uhren werden vorgestellt. Wähle eine andere
 *  Uhrzeit.“ */
export function gapMessage(
  gap: Extract<FieldInstant, { kind: 'gap' }>,
  language: string,
  t: Translate,
): string {
  const date = new Intl.DateTimeFormat(language, {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  }).format(new Date(`${gap.date}T00:00:00Z`));
  return t('dialogs.event.zone.gap', { time: gap.time, date, clock: zoneCityName(gap.clock) });
}

/** The gap message of each field, read on its own clock, `null` where it
 *  names an instant or is not read yet: the editors mark that time field
 *  invalid and show the message. */
export function clockFieldGaps(
  fields: ClockFields,
  language: string,
  t: Translate,
): { start: string | null; end: string | null } {
  const say = (instant: FieldInstant) => (instant.kind === 'gap' ? gapMessage(instant, language, t) : null);
  return {
    start: say(fieldInstant(fields.start, fields.startClock)),
    end: say(fieldInstant(fields.end, fields.endClock)),
  };
}

