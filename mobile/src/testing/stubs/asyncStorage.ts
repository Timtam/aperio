/** What a test finds stored on the phone: nothing, and nothing is kept. */
export default {
  getItem: async (_key: string): Promise<string | null> => null,
  setItem: async (_key: string, _value: string): Promise<void> => undefined,
};
