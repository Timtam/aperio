import { coreRule, installHost, readSettings, type Settings } from '../index';

import { hostThat } from './host';

/** The host has these settings from now on, and the others as if nobody ever set them.
 *  `within` runs what reads them, as `act` does where something is drawn from them. */
export async function storedSettings(
  some: Partial<Settings> = {},
  within: (run: () => Promise<unknown>) => unknown = (run) => run(),
): Promise<void> {
  const settings = { ...coreRule('unset_settings'), ...some };
  const before = installHost(hostThat({ settings: () => settings }));
  try {
    await within(readSettings);
  } finally {
    installHost(before);
  }
}
