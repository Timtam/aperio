import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Asker, EventToOpen, Filled, Opens } from '@aperio/shared';

import i18n from '../i18n';
import { aMonday, anEditor, opensAs, stored } from '@aperio/shared/testing/eventForm';
import { asks, refused, words } from '@aperio/shared/testing/removals';

/**
 * How the phone opens the editor of an event (`mobile/src/state/eventEditors.ts`), run here
 * because it has no test runner: what is asked first is asked over the screen you are on, one
 * editor comes however often you tap, and a screen that comes back after a restart reads its
 * event again without asking.
 */

/** Through a path the type checker does not follow: CI has no packages of the phone. */
const MODULE = '../../mobile/src/state/eventEditors';

const h = vi.hoisted(() => ({
  alert: vi.fn(),
  opens: vi.fn<[unknown], unknown>(),
  answer: null as string | null,
  /** A question of something else is open. */
  isAsking: false,
}));
vi.mock('react-native', () => ({ Alert: { alert: h.alert } }));
const translated = vi.hoisted(() => {
  const words = { t: (key: string) => key, i18n: { language: 'de' } };
  return { useTranslation: () => words };
});
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));
vi.mock('../../mobile/node_modules/react-i18next', () => translated);
vi.mock('../../mobile/src/state/whenAlertCanShow', () => ({ whenAlertCanShow: async () => {} }));
vi.mock('../../mobile/src/state/askQuestion', () => ({
  beginQuestions: (): Asker | null =>
    h.isAsking ? null : { ask: async () => h.answer, done: () => {} },
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (command: string, taken: unknown) =>
    command === 'open_event' ? h.opens(taken) : null,
}));

interface Params {
  open: EventToOpen;
  token: string;
  importNote?: string | null;
}
interface Editors {
  openEventEditor: (
    open: EventToOpen,
    words: { t: unknown; language: string },
    go: (params: Params) => void,
    more?: { importNote?: string | null },
  ) => Promise<Filled>;
  useOpenedEditor: (params: Params) => Opens | null;
}
const editors = async () => (await import(/* @vite-ignore */ MODULE)) as Editors;

const EVENT = aMonday({ id: 'series' });
const SLOT = '2026-11-23T08:00:00Z';
const ROW: EventToOpen = { opens: 'row', id: 'series', calendar_id: 'cal-1', at: SLOT };
const HOW_MUCH = asks('scope', 'Wie viel?', { occurrence: 'Nur diesen', series: 'Ganze Serie' });
/** The editor of one occurrence, with how much of the series is meant said before. */
const ONE_DATE = opensAs(
  anEditor(EVENT, {
    on: stored(EVENT, { slot: SLOT, series: EVENT, is_scope_asked: true }),
    form: { scope: 'occurrence' },
  }),
);

type Taken = { open: Record<string, unknown>; said: { answers: Record<string, string> } };
const taken = () => h.opens.mock.calls.map(([call]) => call as Taken);

async function open(what: EventToOpen, more?: { importNote?: string | null }) {
  const { openEventEditor } = await editors();
  const went: Params[] = [];
  const say = { t: i18n.t.bind(i18n), language: 'de' };
  const filled = await openEventEditor(what, say, (params) => void went.push(params), more);
  return { went, filled };
}

beforeEach(() => {
  h.alert.mockReset();
  h.opens.mockReset().mockReturnValue(opensAs(anEditor(EVENT)));
  h.answer = null;
  h.isAsking = false;
});

describe('opening an editor on the phone', () => {
  it('asks how much of a series is meant before its screen comes', async () => {
    h.answer = 'occurrence';
    h.opens.mockImplementation((call) =>
      'scope' in (call as Taken).said.answers ? ONE_DATE : HOW_MUCH,
    );
    const { went } = await open(ROW);
    expect(went).toHaveLength(1);
    // What was said goes with the route, for a screen that comes back.
    expect(went[0].open).toEqual({ ...ROW, scope: 'occurrence' });
  });

  it('goes nowhere where that is not said, or something else is asked', async () => {
    h.opens.mockReturnValue(HOW_MUCH);
    expect(await open(ROW)).toEqual({ went: [], filled: false });
    h.isAsking = true;
    expect(await open(ROW)).toEqual({ went: [], filled: false });
    expect(h.alert).not.toHaveBeenCalled();
  });

  it('says why there is none', async () => {
    h.opens.mockReturnValue(refused('Der Termin wurde nicht gefunden.'));
    expect(await open(ROW)).toEqual({ went: [], filled: false });
    expect(h.alert.mock.calls[0].slice(0, 2)).toEqual([
      'Termin bearbeiten',
      'Der Termin wurde nicht gefunden.',
    ]);
  });

  it('opens one, however often you tap', async () => {
    let answer = (_: unknown) => {};
    h.opens.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const first = open(ROW);
    await waitFor(() => expect(h.opens).toHaveBeenCalled());
    expect(await open(ROW)).toEqual({ went: [], filled: false });
    answer(opensAs(anEditor(EVENT)));
    expect((await first).went).toHaveLength(1);
  });

  it('hands on what there is to say of a file and of an event it was filled from', async () => {
    h.opens.mockReturnValue(opensAs(anEditor(EVENT), words('Der Kalender bleibt.')));
    const { went, filled } = await open({ opens: 'new' }, { importNote: 'Ohne die Aufgabe.' });
    expect(went[0].importNote).toBe('Ohne die Aufgabe.');
    expect(filled).toBe('Der Kalender bleibt.');
  });
});

describe('the screen of an editor', () => {
  it('has the form that was opened for it', async () => {
    const { went } = await open(ROW);
    const { useOpenedEditor } = await editors();
    const { result } = renderHook(() => useOpenedEditor(went[0]));
    expect(result.current).toHaveProperty('editor.form');
    expect(h.opens).toHaveBeenCalledTimes(1);
  });

  it('reads it again after a restart, and asks nothing', async () => {
    h.opens.mockReturnValue(ONE_DATE);
    const { useOpenedEditor } = await editors();
    const params = { open: { ...ROW, scope: 'occurrence' } as EventToOpen, token: 'old' };
    const { result } = renderHook(() => useOpenedEditor(params));
    expect(result.current).toBeNull();
    await act(async () => {});
    await waitFor(() => expect(result.current).toHaveProperty('editor.form'));
    expect(taken()[0].open).toEqual({ ...ROW, scope: 'occurrence', is_to_look_at: true });
  });
});
