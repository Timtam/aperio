import '@testing-library/jest-dom/vitest';

// The phone asks the core through its native module (`index.ts`). There is none here, so the
// tests ask the same core as WebAssembly, and a host that knows what is stored.
import '@aperio/shared/testing/setup';
