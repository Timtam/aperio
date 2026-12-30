/** What the modules a test loads take of React Native (`vitest.config.ts`). */
export const Alert = {
  alert: (..._args: unknown[]): void => undefined,
};

export const Platform = { OS: 'ios' as 'ios' | 'android' };
