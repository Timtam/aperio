import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';
import type { PendingNews } from '@aperio/shared';

import i18n from '../i18n';

/** The desktop says once what became of the changes that waited: collected, and
 *  only while the window is in front. */

const host = vi.hoisted(() => ({
  changed: null as null | (() => void),
  news: [] as unknown[],
  asked: 0,
  announce: vi.fn(),
  showToast: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string) => {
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
vi.mock('../state/toastContext', () => ({ useToast: () => ({ showToast: host.showToast }) }));
vi.mock('../intl/language', () => ({ applyStoredLanguage: async () => {} }));

import { PendingNewsListener } from './PendingNewsListener';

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
