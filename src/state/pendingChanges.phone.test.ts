import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { PendingChange, PendingChanges } from '@aperio/shared';
import { isReordered, pendingFocusAfter } from '../../mobile/src/state/pendingFocus';
import { hostThat } from '../testing/host';
import { aChange } from '../testing/pendingChanges';

/** The phone's side of the pending changes that is no screen: the one list the
 *  whole app reads, and where the focus goes after a button did something. */

const native = vi.hoisted(() => ({
  answers: [] as (() => Promise<PendingChanges>)[],
}));
vi.mock('../../mobile/modules/cal-ffi', () => ({ default: {} }));

// By a path the type checker does not follow: the phone's packages are not
// installed where it runs over the desktop.
const PHONE = '../../mobile/src/state/pendingChanges';
interface PhoneStore {
  reloadPendingChanges: () => Promise<void>;
  watchPendingChanges: () => () => void;
  pendingListNow: () => PendingChanges | null;
  usePendingChanges: () => { list: PendingChanges | null };
}

const listOf = (...ids: string[]): PendingChanges => ({
  accounts: [],
  changes: ids.map((id) => aChange({ id })),
});
const answer = (list: PendingChanges) => () => Promise.resolve(list);

describe('the list the app holds', () => {
  let store: PhoneStore;
  let ids: () => string[] | null;
  /** The host tells that the list is another. */
  let changed: () => void;
  beforeEach(async () => {
    vi.resetModules();
    native.answers = [];
    const { hostTold, installHost } = await import('@aperio/shared');
    changed = () => hostTold({ kind: 'pending_changes' });
    installHost(hostThat({ pending_changes: () => native.answers.shift()?.() }));
    store = (await import(/* @vite-ignore */ PHONE)) as PhoneStore;
    const { renderHook } = await import('@testing-library/react');
    const seen = renderHook(() => store.usePendingChanges());
    ids = () => seen.result.current.list?.changes.map(({ id }) => id) ?? null;
  });
  const settled = async (work: () => Promise<unknown> | void) => {
    const { act } = await import('@testing-library/react');
    await act(async () => {
      await work();
    });
  };

  it('is read at the start and whenever the core says it changed', async () => {
    native.answers = [answer(listOf('a')), answer(listOf('a', 'b'))];
    let stop = () => {};
    await settled(() => {
      stop = store.watchPendingChanges();
    });
    expect(ids()).toEqual(['a']);
    await settled(() => changed());
    expect(ids()).toEqual(['a', 'b']);
    stop();
    native.answers = [answer(listOf('c'))];
    await settled(() => changed());
    expect(ids(), 'nobody listens any more').toEqual(['a', 'b']);
  });

  it('keeps the newer answer when an older read ends later', async () => {
    let late: (value: PendingChanges) => void = () => {};
    native.answers = [() => new Promise((resolve) => (late = resolve)), answer(listOf('new'))];
    await settled(async () => {
      const older = store.reloadPendingChanges();
      const newer = store.reloadPendingChanges();
      late(listOf('old'));
      await Promise.all([older, newer]);
    });
    expect(ids()).toEqual(['new']);
  });

  it('is there once a read is over, also one that a later read overtook', async () => {
    let late: (value: PendingChanges) => void = () => {};
    native.answers = [answer(listOf('old')), () => new Promise((resolve) => (late = resolve))];
    let there: (string[] | undefined)[] = [];
    await settled(async () => {
      const older = store.reloadPendingChanges().then(() => {
        there = [store.pendingListNow()?.changes.map(({ id }) => id)];
      });
      const newer = store.reloadPendingChanges();
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(there).toEqual([]);
      late(listOf('new'));
      await Promise.all([older, newer]);
    });
    expect(there).toEqual([['new']]);
  });

  it('keeps the list a failed read could not replace', async () => {
    native.answers = [answer(listOf('a')), () => Promise.reject(new Error('kaputt'))];
    await settled(() => store.reloadPendingChanges());
    await settled(() => store.reloadPendingChanges());
    expect(ids()).toEqual(['a']);
  });
});

describe('where the focus goes', () => {
  const after = (...ids: string[]) => ids.map((id) => aChange({ id }));

  it('stays while the button is there, else goes onto the entry', () => {
    const focus = (now: PendingChange[], moved = false) =>
      pendingFocusAfter(['a'], now, 'a', 'retry', moved);
    expect(focus(after('a'))).toEqual({ to: 'stay' });
    expect(focus([aChange({ id: 'a', state: 'landed' })])).toEqual({ to: 'entry', id: 'a' });
    // The button is there, but was taken out with its entry and put in again.
    expect(focus(after('a'), true)).toEqual({ to: 'entry', id: 'a' });
  });

  it('knows an entry that changed its place, and not one that came or went', () => {
    expect(isReordered(['b', 'a'], ['a', 'b'])).toBe(true);
    expect(isReordered(['b', 'a'], ['new', 'b', 'a'])).toBe(false);
    expect(isReordered(['c', 'b', 'a'], ['c', 'a'])).toBe(false);
    expect(isReordered(['a'], [])).toBe(false);
  });

  it('goes to the entry after the one that went, else before it', () => {
    const before = ['a', 'b', 'c'];
    const to = (id: string) => ({ to: 'entry', id });
    expect(pendingFocusAfter(before, after('a', 'c'), 'b', 'discard', false)).toEqual(to('c'));
    expect(pendingFocusAfter(before, after('a', 'b'), 'c', 'discard', false)).toEqual(to('b'));
    expect(pendingFocusAfter(before, after('a'), 'b', 'discard', false)).toEqual(to('a'));
    // Everything it knew is gone, and something new is there.
    expect(pendingFocusAfter(before, after('d'), 'b', 'discard', false)).toEqual(to('d'));
    expect(pendingFocusAfter(before, [], 'b', 'discard', false)).toEqual({ to: 'start' });
  });
});
