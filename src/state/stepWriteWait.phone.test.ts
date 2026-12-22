import { describe, expect, it, vi } from 'vitest';

import type { StepWriteWait } from '@aperio/shared';

/**
 * The phone's "please wait" bridge (decisions 227, 265), run here because the
 * phone has no test runner: the host is shown while a write in steps runs, and
 * the wait settles only after the host says the dialog is gone — on iOS after
 * its dismissal, so what follows never presents over a dialog still leaving.
 *
 * Loaded through a path the type checker does not follow: the desktop's tsc
 * must not pull the phone's module graph in (CI has no mobile packages).
 */
const PHONE_MODULE = '../../mobile/src/state/stepWriteWait';

interface PhoneBridge {
  registerStepWriteWaitHost: (host: { open: () => void; close: () => Promise<void> }) => () => void;
  stepWriteWait: StepWriteWait;
  holdStepWriteWait: () => () => Promise<void>;
  waitForRead: <T>(texts: { title: string; body: string }, read: () => Promise<T>) => Promise<T>;
}

async function bridge(): Promise<PhoneBridge> {
  return (await import(/* @vite-ignore */ PHONE_MODULE)) as PhoneBridge;
}

/** A host that records what it was asked, and closes when told to. */
function recordingHost() {
  const log: string[] = [];
  let finishClose = () => {};
  const host = {
    open: () => {
      log.push('open');
    },
    close: () =>
      new Promise<void>((resolve) => {
        log.push('close asked');
        finishClose = () => {
          log.push('gone');
          resolve();
        };
      }),
  };
  return { host, log, gone: () => finishClose() };
}

describe("the phone's step-write wait", () => {
  it('just writes without a host, or for a write not in steps', async () => {
    const { stepWriteWait, registerStepWriteWaitHost } = await bridge();
    await expect(stepWriteWait(true, async () => 1)).resolves.toBe(1);
    const { host, log } = recordingHost();
    const unregister = registerStepWriteWaitHost(host);
    await expect(stepWriteWait(false, async () => 2)).resolves.toBe(2);
    expect(log).toEqual([]);
    unregister();
  });

  it('settles only once the host says the dialog is gone', async () => {
    const { stepWriteWait, registerStepWriteWaitHost } = await bridge();
    const { host, log, gone } = recordingHost();
    const unregister = registerStepWriteWaitHost(host);
    let settled = false;
    const waited = stepWriteWait(true, async () => 'written').then((v) => {
      settled = true;
      return v;
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(log).toEqual(['open', 'close asked']);
    expect(settled).toBe(false);
    gone();
    await expect(waited).resolves.toBe('written');
    expect(log).toEqual(['open', 'close asked', 'gone']);
    unregister();
  });

  it('closes after a failed write too, and passes the failure on', async () => {
    const { stepWriteWait, registerStepWriteWaitHost } = await bridge();
    const { host, log, gone } = recordingHost();
    const unregister = registerStepWriteWaitHost(host);
    const waited = stepWriteWait(true, async () => {
      throw new Error('refused');
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    gone();
    await expect(waited).rejects.toThrow('refused');
    expect(log).toEqual(['open', 'close asked', 'gone']);
    unregister();
  });

  it('shows a read before a question once it takes longer than a second', async () => {
    const { waitForRead, registerStepWriteWaitHost } = await bridge();
    const { host, log, gone } = recordingHost();
    const unregister = registerStepWriteWaitHost(host);
    const texts = { title: 'Bitte warten', body: 'Aperio liest die Serie.' };
    vi.useFakeTimers();
    try {
      await expect(waitForRead(texts, () => Promise.resolve(1))).resolves.toBe(1);
      await vi.advanceTimersByTimeAsync(5000);
      expect(log).toEqual([]);
      let done: (value: number) => void = () => {};
      const read = waitForRead(texts, () => new Promise<number>((resolve) => (done = resolve)));
      await vi.advanceTimersByTimeAsync(999);
      expect(log).toEqual([]);
      await vi.advanceTimersByTimeAsync(1);
      expect(log).toEqual(['open']);
      done(2);
      await vi.advanceTimersByTimeAsync(0);
      expect(log).toEqual(['open', 'close asked']);
      gone();
      await expect(read).resolves.toBe(2);
    } finally {
      vi.useRealTimers();
      unregister();
    }
  });

  it('opens once across held writes and closes on the release', async () => {
    const { stepWriteWait, registerStepWriteWaitHost, holdStepWriteWait } = await bridge();
    const { host, log, gone } = recordingHost();
    const unregister = registerStepWriteWaitHost(host);
    const release = holdStepWriteWait();
    await stepWriteWait(true, async () => undefined);
    await stepWriteWait(false, async () => undefined);
    await stepWriteWait(true, async () => undefined);
    expect(log).toEqual(['open']);
    const released = release();
    await new Promise((resolve) => setTimeout(resolve, 0));
    gone();
    await released;
    expect(log).toEqual(['open', 'close asked', 'gone']);
    unregister();
  });

  it('opens in the host registered last, and in the one before once that one is gone', async () => {
    const { stepWriteWait, registerStepWriteWaitHost } = await bridge();
    // Two hosts, as while a remount registers the new one before the old
    // one is gone.
    const below = recordingHost();
    const above = recordingHost();
    const unregisterBelow = registerStepWriteWaitHost(below.host);
    const unregisterAbove = registerStepWriteWaitHost(above.host);
    const first = stepWriteWait(true, async () => 1);
    await new Promise((resolve) => setTimeout(resolve, 0));
    above.gone();
    await expect(first).resolves.toBe(1);
    expect(above.log).toEqual(['open', 'close asked', 'gone']);
    expect(below.log).toEqual([]);
    unregisterAbove();
    const second = stepWriteWait(true, async () => 2);
    await new Promise((resolve) => setTimeout(resolve, 0));
    below.gone();
    await expect(second).resolves.toBe(2);
    expect(below.log).toEqual(['open', 'close asked', 'gone']);
    unregisterBelow();
  });

  it('asks nothing more of a host that went while its dialog was up', async () => {
    const { stepWriteWait, registerStepWriteWaitHost, holdStepWriteWait } = await bridge();
    const below = recordingHost();
    const above = recordingHost();
    const unregisterBelow = registerStepWriteWaitHost(below.host);
    const unregisterAbove = registerStepWriteWaitHost(above.host);
    const release = holdStepWriteWait();
    await stepWriteWait(true, async () => undefined);
    expect(above.log).toEqual(['open']);
    // The host goes mid-pass; closing its dialog is its own going's work
    // (nativeWaitHost's dispose), not the bridge's.
    unregisterAbove();
    await release();
    expect(above.log).toEqual(['open']);
    expect(below.log).toEqual([]);
    unregisterBelow();
  });
});
