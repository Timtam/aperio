import { installCore } from '../index';

/** For a test: hear every rule asked from here on, with its arguments, until
 *  the function it answers is called. The rules themselves still answer. */
export function watchCore(heard: (rule: string, args: readonly unknown[]) => void): () => void {
  const door = installCore(null);
  if (door === null) throw new Error('no core to watch: the setup of the tests installs it');
  installCore({
    ...door,
    rule: (name, argumentsJson) => {
      heard(name, (JSON.parse(argumentsJson) as unknown[] | null) ?? []);
      return door.rule(name, argumentsJson);
    },
  });
  return () => {
    installCore(door);
  };
}
