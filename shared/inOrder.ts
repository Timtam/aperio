/**
 * Runs what it is given one after the other, in the order it came, whatever became of the one
 * before: for changes of one thing of which the last is to count, where nothing else keeps
 * their order.
 */
export function inOrder(): <T>(run: () => Promise<T>) => Promise<T> {
  let last: Promise<unknown> = Promise.resolve();
  return (run) => {
    const next = last.then(run, run);
    last = next;
    return next;
  };
}
