import {
  carryOfferFor,
  carryOfferText,
  type CarriedZone,
  type CarryableFields,
  type CarryPlan,
  type CarryScope,
  type CopyZonesAsked,
  type FutureCopiesAsked,
  type OccurrenceCopiesAsked,
  type ZoneCarry,
  type ZoneOffer,
} from '@aperio/shared';

type Translate = (key: string, values?: Record<string, unknown>) => string;
type Plan = CarryPlan;
export type CarryOffer = ZoneOffer;

/** The offer from each copy's verdict as read before the question
 *  (`carryOfferFor`): a series' zone carried to its copies (stage 13), each
 *  copy asked of the changed event's zones (3.9a, `copyZones`, with the
 *  changed event `after` its save), what "Nur diesen Termin" does to each
 *  copy and how its occurrence takes the zones (3.9b and 3.9c,
 *  `occurrences`), or what "Diesen und alle folgenden" does to each copy
 *  from its cut (3.9d, `future`). `null` where none of these was asked. */
export function carryOfferOf(
  plan: Plan,
  scope: CarryScope,
  zoneMoved: boolean,
  zoneVerdicts: Record<string, ZoneCarry> | null,
  copyZones: CopyZonesAsked | null,
  after: Pick<CarryableFields, 'all_day' | 'zone'>,
  occurrences: OccurrenceCopiesAsked | null,
  future: FutureCopiesAsked | null = null,
): CarryOffer | null {
  return carryOfferFor({
    plan,
    scope,
    after,
    zoneMoved,
    zoneVerdicts,
    copyZones,
    occurrences,
    future,
  });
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
  zonesTo: CarriedZone | null;
  /** The changed event is a single or one occurrence: an edge without a
   *  zone is named as the device's clock (`carryFieldNames`,
   *  `carryZonesNamed`). */
  ownClock?: boolean;
  calendarName: (id: string) => string;
  t: Translate;
}): { nothingToCarry: boolean; message: string } {
  const { plan, offer, scope, calendarName, t } = input;
  const { offerMessage, zoneReasons } = carryOfferText({ ...input, ownClock: input.ownClock ?? false });
  const skipped = plan.skipped.map((target) =>
    t('dialogs.eventGroupCarry.skipped', { calendar: calendarName(target.calendar_id) }),
  );
  // Which occurrences it is about, as the screen says it after the message,
  // whether or not there is anything to ask.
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
  if (offer?.nothingToCarry) {
    return {
      nothingToCarry: true,
      message: [t('dialogs.eventGroupCarry.nothingToCarry'), ...zoneReasons, ...skipped, ...about].join(
        ' ',
      ),
    };
  }
  const targets = (offer?.targets ?? plan.targets).map((target) =>
    t('dialogs.eventGroupCarry.target', { calendar: calendarName(target.calendar_id) }),
  );
  return {
    nothingToCarry: false,
    message: [offerMessage, ...about, ...targets, ...zoneReasons, ...skipped].join('\n'),
  };
}
