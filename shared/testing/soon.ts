import { vi } from 'vitest';

/** Waits until `check` no longer fails, as long as a busy machine may take. For a test that has
 *  no Testing Library; the others have its `waitFor`. */
export const soon = (check: () => void): Promise<void> => vi.waitFor(check, { timeout: 10_000 });
