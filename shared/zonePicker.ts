// The list a time zone is chosen from (`cal_core::zone_picker`).

import { coreRule } from './core';
import type { EdgePick } from './generated/EdgePick';
import type { ZonePicker } from './generated/ZonePicker';
import type { ZonesAsked } from './generated/ZonesAsked';
import type { ZoneRegion } from './generated/ZoneRegion';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type { EdgePick, ZonesAsked };

const REGIONS: readonly ZoneRegion[] = [
  'africa',
  'america',
  'antarctica',
  'asia',
  'atlantic',
  'australia',
  'europe',
  'indian',
  'pacific',
];

/** The rows for what was typed. A zone is found by the name of its region too. */
export function zonesToChoose(asked: ZonesAsked, query: string, t: Translate): ZonePicker {
  const names = REGIONS.map((region) => ({
    region,
    name: t(`dialogs.seriesTimeZone.region.${region}`),
  }));
  return coreRule('zone_picker', asked, query, names);
}
