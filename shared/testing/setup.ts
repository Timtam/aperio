import { afterEach, beforeEach } from 'vitest';

import { installHost } from '../index';
import './core';
import { hostThat } from './host';
import { nothingStored, settingsHost } from './settingsHost';

// The host answers what is stored on the device, until a test stands in with another.
beforeEach(() => void installHost(hostThat(settingsHost)));
afterEach(nothingStored);
