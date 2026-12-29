import { act } from '@testing-library/react';

import { coreRule, installHost, readSettings, type Settings } from '@aperio/shared';

import { hostThat } from './host';

/** The host has these settings from now on, and the others as if nobody ever set them. */
export async function storedSettings(some: Partial<Settings> = {}): Promise<void> {
  const settings = { ...coreRule('unset_settings'), ...some };
  const before = installHost(hostThat({ settings: () => settings }));
  try {
    await act(readSettings);
  } finally {
    installHost(before);
  }
}
