import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';
import type { PendingLeft, PendingNews } from '@aperio/shared';

import i18n from '../i18n';

/** The desktop says once what became of the changes that waited: collected, and
 *  only while the window is in front. */

const host = vi.hoisted(() => ({
  changed: null as null | (() => void),
  news: [] as unknown[],
  asked: 0,
  left: { waiting: [], questions: [], failed: [], signIn: [], goesNow: false } as PendingLeft,
  notify: vi.fn(async (..._said: unknown[]) => {}),
  announce: vi.fn(),
  showToast: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string) => {
    if (cmd === 'pending_left') return host.left;
    if (cmd !== 'pending_news') return null;
    host.asked += 1;
    return host.news.splice(0);
  },
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, tell: () => void) => {
    if (name === 'pending-changes') host.changed = tell;
    return () => {
      host.changed = null;
    };
  },
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => host.announce }));
vi.mock('../state/notify', () => ({ notify: host.notify }));
vi.mock('../state/toastContext', () => ({ useToast: () => ({ showToast: host.showToast }) }));
vi.mock('../intl/language', () => ({ applyStoredLanguage: async () => {} }));

import { PendingNewsListener } from './PendingNewsListener';

const NOTHING = { ...host.left };
const news = (state: PendingNews['state'], title: string): PendingNews => ({
  id: title,
  item: title,
  account_id: 'google',
  account_name: null,
  kind: 'edit_task',
  of_a_move: false,
  of_split: false,
  new_part_stays: false,
  origin: null,
  state,
  title,
  occurrence: null,
  reason: null,
  back: [],
});
const pass = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
const inFront = vi.spyOn(document, 'hasFocus');

beforeEach(async () => {
  vi.useFakeTimers();
  inFront.mockReturnValue(true);
  await i18n.changeLanguage('de');
});
afterEach(() => {
  vi.useRealTimers();
  host.news = [];
  host.asked = 0;
  host.announce.mockClear();
  host.showToast.mockClear();
  host.notify.mockClear();
  host.left = NOTHING;
});

describe('the news of the changes that waited', () => {
  it('collects what arrives one after the other into one announcement', async () => {
    render(<PendingNewsListener />);
    await pass(2_000);
    expect(host.announce).not.toHaveBeenCalled();
    host.news.push(news('landed', 'Milch'));
    act(() => host.changed?.());
    await pass(1_000);
    host.news.push(news('landed', 'Brot'));
    act(() => host.changed?.());
    await pass(1_000);
    expect(host.announce).not.toHaveBeenCalled();
    await pass(1_000);
    const text = '2 Änderungen sind beim Anbieter angekommen.';
    expect(host.announce.mock.calls).toEqual([[text, 'polite']]);
    // The card is no second announcement of the same words.
    expect(host.showToast.mock.calls).toEqual([[{ message: text, announced: true }]]);
  });

  it('says at once what needs you', async () => {
    host.news.push(news('question', 'Milch'));
    render(<PendingNewsListener />);
    await pass(2_000);
    expect(host.announce).toHaveBeenCalledWith(
      expect.stringContaining('wartet auf deine Entscheidung'),
      'assertive',
    );
  });

  it('names one occurrence by its day', async () => {
    const occurrence = new Date(2026, 11, 24, 9, 30).toISOString();
    host.news.push({ ...news('landed', 'Yoga'), kind: 'delete_event', occurrence });
    render(<PendingNewsListener />);
    await pass(2_000);
    expect(host.announce).toHaveBeenCalledWith(
      '„Yoga am 24. Dezember 2026“ ist jetzt auch beim Anbieter gelöscht.',
      'polite',
    );
  });

  it('waits until the window is in front, where nobody would hear it before', async () => {
    inFront.mockReturnValue(false);
    host.news.push(news('refused', 'Milch'));
    const view = render(<PendingNewsListener />);
    await pass(2_000);
    act(() => host.changed?.());
    await pass(2_000);
    // Not even asked: what was asked for counts as told.
    expect(host.asked).toBe(0);
    inFront.mockReturnValue(true);
    act(() => void window.dispatchEvent(new Event('focus')));
    await pass(2_000);
    expect(host.announce).toHaveBeenCalledTimes(1);
    view.unmount();
    act(() => void window.dispatchEvent(new Event('focus')));
    await pass(2_000);
    expect(host.asked).toBe(1);
    expect(host.changed).toBeNull();
  });
});

describe('while Aperio is not in front', () => {
  const said = () => host.notify.mock.calls.map(([title, body, , tap]) => [title, body, tap]);
  const TITLE = 'Ausstehende Änderungen';
  const changes = async (left: Partial<PendingLeft>) => {
    host.left = { ...NOTHING, ...left };
    act(() => host.changed?.());
    await pass(2_000);
  };

  it('a notification says what needs you, once, and a click opens the list', async () => {
    render(<PendingNewsListener />);
    await pass(2_000);
    inFront.mockReturnValue(false);
    await changes({ waiting: ['w'] });
    expect(said()).toEqual([]);
    await changes({ failed: ['a'], questions: ['b'] });
    const text = '1 Änderung wartet auf deine Entscheidung. 1 Änderung ist fehlgeschlagen.';
    expect(said()).toEqual([[TITLE, text, { pendingChanges: true }]]);
    // Nothing new, and then less.
    await changes({ failed: ['a'], questions: ['b'] });
    await changes({ failed: ['a'] });
    expect(said()).toHaveLength(1);
    await changes({ failed: ['a', 'c'] });
    expect(said().at(-1)?.[1]).toBe('2 Änderungen sind fehlgeschlagen.');
    // Tried again, which failed once more.
    await changes({ failed: ['a'], waiting: ['c'] });
    await changes({ failed: ['a', 'c'] });
    expect(said()).toHaveLength(3);
    // Nobody heard the news themselves so far.
    expect(host.asked).toBe(1);
  });

  it('names nothing you were in front of already', async () => {
    host.left = { ...NOTHING, failed: ['a'] };
    render(<PendingNewsListener />);
    await pass(2_000);
    inFront.mockReturnValue(false);
    await changes({ failed: ['a'] });
    expect(said()).toEqual([]);
    await changes({ failed: ['a', 'b'] });
    expect(said()).toHaveLength(1);
  });

  it('names an account to sign in to once you leave, as nothing said so before', async () => {
    host.left = { ...NOTHING, signIn: ['a'] };
    render(<PendingNewsListener />);
    await pass(2_000);
    const leaves = async (away: boolean) => {
      inFront.mockReturnValue(!away);
      act(() => void window.dispatchEvent(new Event(away ? 'blur' : 'focus')));
      await pass(2_000);
    };
    expect(said()).toEqual([]);
    await leaves(true);
    const text = '1 Änderung wartet, bis du dich neu angemeldet hast.';
    expect(said()).toEqual([[TITLE, text, { pendingChanges: true }]]);
    await leaves(false);
    await leaves(true);
    expect(said()).toHaveLength(1);
  });

  it('says it once, when nothing is on its way any more', async () => {
    render(<PendingNewsListener />);
    await pass(2_000);
    inFront.mockReturnValue(false);
    await changes({ failed: ['a'], goesNow: true });
    await changes({ failed: ['a', 'b'], goesNow: true });
    expect(said()).toEqual([]);
    await changes({ failed: ['a', 'b'] });
    expect(said().map(([, text]) => text)).toEqual(['2 Änderungen sind fehlgeschlagen.']);
  });
});
