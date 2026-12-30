import { act } from '@testing-library/react';

import type { Settings } from '@aperio/shared';
import { storedSettings as stored } from '@aperio/shared/testing/settings';

/** The host has these settings from now on, and a view that is drawn shows them. */
export const storedSettings = (some?: Partial<Settings>): Promise<void> => stored(some, act);
