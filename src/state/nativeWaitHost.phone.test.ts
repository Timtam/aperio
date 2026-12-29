import { describe, expect, it, vi } from 'vitest';

/**
 * The phone's "please wait" alert is the system's own since 2026-12-01
 * (Toni): when it opens and closes is `nativeWaitHost`, apart from the
 * alert itself. Its close settles only once the alert is gone, waits for an
 * alert still showing, never opens or closes under the app lock's cover, and
 * a dismissal the system never reports does not hold the save forever. The
 * phone has no test runner of its own, so its module runs here.
 */

/** The phone's module, through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const HOST = '../../mobile/src/state/nativeWaitHost';

type Texts = { title: string; body: string };
type Host = { open: (texts?: Texts) => void; close: () => Promise<void>; dispose: () => void };
type Deps = {
  show: (texts: Texts | undefined) => Promise<void>;
  hide: () => Promise<void>;
  isCoverVisible: () => boolean;
  whenCoverGone: () => Promise<void>;
  whenReleased: () => Promise<boolean>;
  delay: (ms: number) => Promise<void>;
};
type HostModule = {
  nativeWaitHost: (deps: Deps) => Host;
  SHOW_TIMEOUT_MS: number;
  DISMISS_TIMEOUT_MS: number;
  ANNOUNCE_DELAY_MS: number;
};

const load = async () => (await import(/* @vite-ignore */ HOST)) as HostModule;

/** A promise settled from outside. */
function gate<T = void>() {
  let settle: (value: T) => void = () => {};
  const promise = new Promise<T>((resolve) => {
    settle = resolve;
  });
  return { promise, settle };
}

const never = () => new Promise<never>(() => {});
const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function fakes(over: Partial<Deps> = {}): Deps & { [K in keyof Deps]: ReturnType<typeof vi.fn> } {
  return {
    show: vi.fn(() => Promise.resolve()),
    hide: vi.fn(() => Promise.resolve()),
    isCoverVisible: vi.fn(() => false),
    whenCoverGone: vi.fn(() => Promise.resolve()),
    whenReleased: vi.fn(() => Promise.resolve(false)),
    delay: vi.fn(() => Promise.resolve()),
    ...over,
  } as never;
}

describe('the native wait alert', () => {
  it('shows the words, and the close settles only once the alert is gone', async () => {
    const { nativeWaitHost, DISMISS_TIMEOUT_MS, ANNOUNCE_DELAY_MS } = await load();
    const hidden = gate();
    const deps = fakes({
      hide: vi.fn(() => hidden.promise),
      // The dismissal's fallback never comes: only the alert's going ends it.
      delay: vi.fn((ms: number) => (ms === DISMISS_TIMEOUT_MS ? never() : Promise.resolve())),
    });
    const host = nativeWaitHost(deps);
    host.open({ title: 'Feedback', body: 'Wird gesendet …' });
    await flush();
    expect(deps.show).toHaveBeenCalledWith({ title: 'Feedback', body: 'Wird gesendet …' });

    let closed = false;
    const closing = host.close().then(() => {
      closed = true;
    });
    await flush();
    expect(deps.hide).toHaveBeenCalledTimes(1);
    expect(closed).toBe(false);
    hidden.settle();
    await closing;
    // What follows speaks a moment after the alert is gone.
    expect(deps.delay).toHaveBeenCalledWith(ANNOUNCE_DELAY_MS);
  });

  it('never opens under the lock cover when the close comes first', async () => {
    const { nativeWaitHost, ANNOUNCE_DELAY_MS } = await load();
    const cover = gate();
    const deps = fakes({
      isCoverVisible: vi.fn(() => true),
      whenCoverGone: vi.fn(() => cover.promise),
    });
    const host = nativeWaitHost(deps);
    host.open();
    const closing = host.close();
    cover.settle();
    await closing;
    await flush();
    expect(deps.show).not.toHaveBeenCalled();
    expect(deps.hide).not.toHaveBeenCalled();
    // The cover was up: what follows waits a moment all the same.
    expect(deps.delay).toHaveBeenCalledWith(ANNOUNCE_DELAY_MS);
  });

  it('waits for an alert still showing, at most a while, then closes it', async () => {
    const { nativeWaitHost, SHOW_TIMEOUT_MS } = await load();
    const deps = fakes({ show: vi.fn(() => never()) });
    const host = nativeWaitHost(deps);
    host.open();
    await flush();
    await host.close();
    expect(deps.delay).toHaveBeenCalledWith(SHOW_TIMEOUT_MS);
    expect(deps.hide).toHaveBeenCalledTimes(1);
  });

  it('closes its alert when the host goes, and never opens one still waiting', async () => {
    const { nativeWaitHost } = await load();
    const shown = fakes();
    const host = nativeWaitHost(shown);
    host.open();
    await flush();
    host.dispose();
    expect(shown.hide).toHaveBeenCalledTimes(1);

    const cover = gate();
    const waiting = fakes({ whenCoverGone: vi.fn(() => cover.promise) });
    const later = nativeWaitHost(waiting);
    later.open();
    later.dispose();
    cover.settle();
    await flush();
    expect(waiting.show).not.toHaveBeenCalled();
    expect(waiting.hide).not.toHaveBeenCalled();
  });

  it('ends a close whose dismissal the system never reports', async () => {
    const { nativeWaitHost, DISMISS_TIMEOUT_MS } = await load();
    const deps = fakes({ hide: vi.fn(() => never()) });
    const host = nativeWaitHost(deps);
    host.open();
    await flush();
    await host.close();
    expect(deps.delay).toHaveBeenCalledWith(DISMISS_TIMEOUT_MS);
  });
});
