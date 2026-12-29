/**
 * Dropped things that are on their way, each to the last place it was dropped on, in the
 * whole window: one can be dropped on a row of the sidebar while it is on its way to another.
 *
 * What is dragged is the thing as its row had it. So a drop of one that is still on its way
 * waits until it is there and goes on from that; dropped on the same place once more there is
 * nothing left to do.
 */
export function onTheirWay<T, P>(
  placeOf: (item: T) => P,
  isThere: (at: P, to: P) => boolean,
): (key: string, item: T, to: P, move: (now: T) => Promise<T>) => void {
  const going = new Map<string, { to: P; arrived: Promise<T> }>();
  // `move` takes it there, and gives it as it stands then.
  return (key, item, to, move) => {
    const before = going.get(key);
    if (isThere(before?.to ?? placeOf(item), to)) return;
    const run = async () => {
      const now = (await before?.arrived) ?? item;
      return isThere(placeOf(now), to) ? now : move(now);
    };
    const arrived = run().finally(() => {
      if (going.get(key)?.arrived === arrived) going.delete(key);
    });
    going.set(key, { to, arrived });
  };
}
