// How a surface waits while a series is read.

/**
 * How a surface waits while a series is read before its question: its "please
 * wait" dialog is up while `read` runs, and gone before this settles.
 */
export type ReadWait = <T>(read: () => Promise<T>) => Promise<T>;

/** How long a read runs before a surface shows that it waits: short enough
 *  that nothing else is opened meanwhile, which the question or the wait of
 *  the write would land on, long enough that a read from the cache shows
 *  nothing. */
export const SLOW_READ_MS = 300;

/**
 * Run `read`, with the surface's wait around it where it takes longer than
 * `after`: a drop or a key press shows nothing while the provider is asked, and
 * silence reads as "nothing happened". `show` answers whether it opened one;
 * `hide` settles once it is gone. `failed` is for a surface that has nowhere
 * else to say it: the wait on screen turns into the reason, and what it
 * answers is thrown on; without it the wait is hidden as after any read.
 */
export async function waitingWhenSlow<T>(
  read: () => Promise<T>,
  wait: {
    show: () => boolean;
    hide: () => Promise<void>;
    failed?: (err: unknown) => unknown;
  },
  after: number = SLOW_READ_MS,
): Promise<T> {
  let shown = false;
  const timer = setTimeout(() => {
    shown = wait.show();
  }, after);
  try {
    return await read();
  } catch (err) {
    if (!shown || !wait.failed) throw err;
    shown = false;
    throw wait.failed(err);
  } finally {
    clearTimeout(timer);
    if (shown) await wait.hide();
  }
}
