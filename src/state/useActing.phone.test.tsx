import { act, renderHook } from '@testing-library/react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import type { Asker, Became, ContainerActions, Question } from '@aperio/shared';

import { Platform } from '../test-stubs/reactNative';

// What a screen of the phone holds while it does something with a list or a label: one
// thing at a time, and a line for what did not stand.

const h = vi.hoisted(() => ({
  said: [] as string[],
  answer: (_: string | null) => {},
  isAsking: false,
}));
vi.mock('../../mobile/src/a11y/said', () => ({
  showSaid: (show: (text: string) => void, text: string, said = text) => {
    show(text);
    h.said.push(said);
  },
}));
vi.mock('../../mobile/src/state/askQuestion', () => ({
  beginQuestions: () =>
    h.isAsking
      ? null
      : {
          ask: () => new Promise<string | null>((resolve) => void (h.answer = resolve)),
          done: () => {},
        },
}));
const translated = vi.hoisted(() => {
  const t = (key: string, vars?: { message?: string }) => `${key} ${vars?.message ?? ''}`.trim();
  return { useTranslation: () => ({ t, i18n: { language: 'de' } }) };
});
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));
vi.mock('../../mobile/node_modules/react-i18next', () => translated);

interface Acting {
  actions: ContainerActions;
  busy: boolean;
  error: string | null;
  act(acting: () => Promise<Became>): Promise<Became | null>;
  ask(acting: (asker: Asker) => Promise<Became | null>): Promise<Became | null>;
}
const PATH = '../../mobile/src/state/useContainerActions';
let useActing: () => Acting;
beforeAll(async () => {
  ({ useActing } = (await import(/* @vite-ignore */ PATH)) as { useActing: () => Acting });
});
beforeEach(() => {
  Object.assign(h, { said: [], isAsking: false });
  Platform.OS = 'ios';
});

const became = (said: string, stands: Became['stands'] = 'whole'): Became => ({
  said,
  stands,
  answer: null,
});

describe('one thing at a time', () => {
  it('leaves a second tap without effect while the first is on its way', async () => {
    const { result } = renderHook(() => useActing());
    let finish = (_: Became) => {};
    const second = vi.fn(async () => became('zwei'));
    let first: Promise<Became | null> = Promise.resolve(null);
    act(() => {
      first = result.current.act(() => new Promise((resolve) => void (finish = resolve)));
    });
    expect(result.current.busy).toBe(true);
    await act(async () => expect(await result.current.act(second)).toBeNull());
    expect(second).not.toHaveBeenCalled();
    await act(async () => {
      finish(became('eins'));
      expect((await first)?.said).toBe('eins');
    });
    expect(result.current.busy).toBe(false);
    await act(async () => expect((await result.current.act(second))?.said).toBe('zwei'));
  });

  it('is not busy while it only asks', async () => {
    const { result } = renderHook(() => useActing());
    let finish = () => {};
    let told: Promise<Became | null> = Promise.resolve(null);
    act(() => {
      told = result.current.ask(async (asker) => {
        if ((await asker.ask({} as Question)) === null) return null;
        await new Promise<void>((resolve) => void (finish = resolve));
        return became('gelöscht');
      });
    });
    expect(result.current.busy).toBe(false);
    await act(async () => h.answer('yes'));
    expect(result.current.busy).toBe(true);
    await act(async () => {
      finish();
      expect((await told)?.said).toBe('gelöscht');
    });
    expect(result.current.busy).toBe(false);

    h.isAsking = true;
    const other = vi.fn();
    await act(async () => expect(await result.current.ask(other)).toBeNull());
    expect(other).not.toHaveBeenCalled();
  });
});

describe('what did not stand', () => {
  it('shows and is said, until the next try', async () => {
    const { result } = renderHook(() => useActing());
    const fails = async () => became('Bitte gib einen Namen ein.', 'nothing');
    await act(async () => expect(await result.current.act(fails)).toBeNull());
    expect(result.current.error).toBe('Bitte gib einen Namen ein.');
    expect(h.said).toEqual(['Bitte gib einen Namen ein.']);
    await act(async () => void (await result.current.act(async () => became('ja'))));
    expect(result.current.error).toBeNull();
    // The half of it is left to the screen to say, as it is what became of it.
    const half = async () => became('Nur zum Teil.', 'partly');
    await act(async () => expect((await result.current.act(half))?.said).toBe('Nur zum Teil.'));
    expect(result.current.error).toBe('Nur zum Teil.');
    expect(h.said).toHaveLength(1);
    // TalkBack reads the line by itself.
    Platform.OS = 'android';
    await act(async () => expect((await result.current.act(half))?.said).toBe(''));
    expect(result.current.error).toBe('Nur zum Teil.');
  });
});
