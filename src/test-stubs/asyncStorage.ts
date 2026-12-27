/**
 * What the phone modules a desktop test loads take from AsyncStorage, for the test run, as
 * `reactNative.ts` does for React Native: a store that is empty and keeps nothing.
 */
export default {
  getItem: async (_key: string): Promise<string | null> => null,
  setItem: async (_key: string, _value: string): Promise<void> => undefined,
};
