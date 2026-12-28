import { hostCall } from '@aperio/shared';

/**
 * Whether this is a FRESH instance that should be offered the first-launch
 * wizard (DESIGN.md §19.11): the host looks at the data, not at a stored flag —
 * an established install that already has some, or that already set up sync or
 * accounts, is never re-prompted. The caller pairs this with a device-local
 * "already shown" marker so an empty instance that dismissed the wizard isn't
 * offered it again.
 */
export const isFreshInstance = (): Promise<boolean> => hostCall('is_fresh_instance');
