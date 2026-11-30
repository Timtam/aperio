/**
 * What the phone modules a desktop test loads take from React Native, for
 * the test run (vitest.config.ts aliases `react-native` here). CI's Frontend
 * job installs only the root packages, so the real React Native is not
 * there; a test replaces these with `vi.mock('react-native', ...)` where it
 * needs to see the calls.
 */
export const Alert = {
  alert: (..._args: unknown[]): void => undefined,
};

export const Platform = { OS: 'ios' as 'ios' | 'android' };
