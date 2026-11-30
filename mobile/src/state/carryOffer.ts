import {
  zoneCityName,
  zoneOffer,
  zoneRefusalText,
  type CarryField,
  type CarryPlan,
  type CarryScope,
  type ZoneCarry,
  type ZoneOffer,
} from '@aperio/shared';

type Translate = (key: string, values?: Record<string, unknown>) => string;
type Plan = CarryPlan;
export type CarryOffer = ZoneOffer;

/** The changed fields that are the series' times: a copy that is no series
 *  there does not get them. Mirrors the desktop. */
const TIME_FIELDS: readonly CarryField[] = ['start', 'end', 'all_day'];

/** A series' zone carried to its copies (stage 13): the offer from each
 *  copy's verdict as read before the question. `null` where the carry moves
 *  no zone. */
export function carryOfferOf(
  plan: Plan,
  scope: CarryScope,
  zoneMoved: boolean,
  zoneVerdicts: Record<string, ZoneCarry> | null,
): CarryOffer | null {
  return scope === 'series' && zoneMoved && zoneVerdicts && plan.changed.includes('zone')
    ? zoneOffer(plan, new Map(Object.entries(zoneVerdicts)))
    : null;
}

/**
 * What the carry question says (DESIGN-event-groups.md, Stufe 2): the
 * question with how far the copies move and how many do not get the zone
 * (`offerMessage`), and why each copy that does not get the zone does not
 * (`zoneReasons`) — the series refused with their reason, then the copies
 * that are no series there. Shared by the editor's native question and the
 * carry screen's report, so both say the same.
 */
export function carryOfferText(input: {
  plan: Plan;
  offer: CarryOffer | null;
  /** The series' new zone, named by its city. */
  zoneTo: string | null;
  calendarName: (id: string) => string;
  t: Translate;
}): { offerMessage: string; zoneReasons: string[] } {
  const { plan, offer, zoneTo, calendarName, t } = input;
  const fieldName = (field: CarryField) =>
    field === 'zone'
      ? t('dialogs.eventGroupCarry.field.zone', { zone: zoneCityName(zoneTo) })
      : t(`dialogs.eventGroupCarry.field.${field}`);
  const zoneReasons = offer
    ? [
        ...offer.refused.map(({ target, verdict }) =>
          t('dialogs.eventGroupCarry.zoneRefused', {
            calendar: calendarName(target.calendar_id),
            reason: zoneRefusalText(verdict, zoneTo, t),
          }),
        ),
        // Where the save also changed the series' times, the sentence says
        // the copy does not get them: a single event elsewhere keeps its own
        // (146a).
        ...offer.notASeries.map((target) =>
          t(
            plan.changed.some((field) => TIME_FIELDS.includes(field))
              ? 'dialogs.eventGroupCarry.zoneNotASeriesTimes'
              : 'dialogs.eventGroupCarry.zoneNotASeries',
            { calendar: calendarName(target.calendar_id) },
          ),
        ),
      ]
    : [];
  const question = t('dialogs.eventGroupCarry.message', {
    count: offer ? offer.targets.length : plan.targets.length,
    fields: plan.changed.map(fieldName).join(', '),
  });
  if (!offer) return { offerMessage: question, zoneReasons };
  const days = offer.days.map(({ days: moved, count }) =>
    t(
      moved < 0
        ? 'dialogs.eventGroupCarry.zoneDaysEarlier'
        : 'dialogs.eventGroupCarry.zoneDaysLater',
      {
        count,
        days: t('dialogs.eventGroupCarry.dayCount', { count: Math.abs(moved) }),
      },
    ),
  );
  const refusedCount = offer.refused.length + plan.skipped.length;
  const refused =
    refusedCount > 0
      ? [t('dialogs.eventGroupCarry.zoneRefusedCount', { count: refusedCount })]
      : [];
  return { offerMessage: [question, ...days, ...refused].join(' '), zoneReasons };
}

/**
 * The whole carry question as one message, for a native alert (Toni,
 * 2026-11-30: the question native, the carry screen only for the report):
 * the question, which occurrences it is about, the copies it writes, by
 * their calendar, and the copies it may not write — before the user decides,
 * as the screen said them. `nothingToCarry`: no copy can take the change,
 * and the message says why; there is nothing to ask.
 */
export function carryQuestion(input: {
  plan: Plan;
  offer: CarryOffer | null;
  scope: CarryScope;
  zoneTo: string | null;
  calendarName: (id: string) => string;
  t: Translate;
}): { nothingToCarry: boolean; message: string } {
  const { plan, offer, scope, calendarName, t } = input;
  const { offerMessage, zoneReasons } = carryOfferText(input);
  const skipped = plan.skipped.map((target) =>
    t('dialogs.eventGroupCarry.skipped', { calendar: calendarName(target.calendar_id) }),
  );
  if (offer?.nothingToCarry) {
    return {
      nothingToCarry: true,
      message: [t('dialogs.eventGroupCarry.nothingToCarry'), ...zoneReasons, ...skipped].join(' '),
    };
  }
  const targets = (offer?.targets ?? plan.targets).map((target) =>
    t('dialogs.eventGroupCarry.target', { calendar: calendarName(target.calendar_id) }),
  );
  const about =
    scope === 'series'
      ? []
      : [
          t(
            scope === 'future'
              ? 'dialogs.eventGroupCarry.scopeFuture'
              : 'dialogs.eventGroupCarry.scopeOccurrence',
          ),
        ];
  return {
    nothingToCarry: false,
    message: [offerMessage, ...about, ...targets, ...zoneReasons, ...skipped].join('\n'),
  };
}
