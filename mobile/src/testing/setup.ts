import '@testing-library/jest-dom/vitest';

import { configure } from '@testing-library/react';

// The phone asks the core through its native module (`index.ts`). There is none here, so the
// tests ask the same core as WebAssembly, and a host that knows what is stored.
import '@aperio/shared/testing/setup';

// How long a test may wait for something to appear, for the reason `testTimeout` is long.
configure({ asyncUtilTimeout: 10_000 });
