import { act, renderHook } from '@testing-library/react';
import { beforeAll, beforeEach, expect, it, vi } from 'vitest';

// Leaving an editor of the phone: whatever way it is left, `beforeRemove` of the screen
// comes first.

type Left = (event: { data: { action: string } }) => void;

const h = vi.hoisted(() => ({
  answer: (_: string | null) => {},
  asked: 0,
  went: [] as string[],
  /** What is held back, while it is. */
  held: null as Left | null,
}));
vi.mock('@react-navigation/native', () => ({
  useNavigation: () => ({ dispatch: (action: string) => void h.went.push(action) }),
  usePreventRemove: (isHeld: boolean, left: Left) => void (h.held = isHeld ? left : null),
}));
vi.mock('../../mobile/src/state/askQuestion', () => ({
  beginQuestions: () => ({
    ask: () => {
      h.asked += 1;
      return new Promise<string | null>((resolve) => void (h.answer = resolve));
    },
    done: () => {},
  }),
}));
const translated = vi.hoisted(() => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'de' } }),
}));
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));
vi.mock('../../mobile/node_modules/react-i18next', () => translated);

const PATH = '../../mobile/src/state/useUnsaved';
let useUnsaved: (isChanged: boolean) => (leave: () => void) => void;
beforeAll(async () => {
  ({ useUnsaved } = (await import(/* @vite-ignore */ PATH)) as { useUnsaved: typeof useUnsaved });
});
beforeEach(() => void Object.assign(h, { asked: 0, went: [], held: null }));

const back = () => h.held?.({ data: { action: 'back' } });

it('holds nothing back where nothing was typed', () => {
  renderHook(() => useUnsaved(false));
  expect(h.held).toBeNull();
});

it('asks before the screen goes, and lets it go as you say', async () => {
  renderHook(() => useUnsaved(true));
  back();
  await act(async () => h.answer(null));
  expect([h.asked, h.went]).toEqual([1, []]);
  back();
  await act(async () => h.answer('yes'));
  expect([h.asked, h.went]).toEqual([2, ['back']]);
});

it('does not ask once it is saved', () => {
  const { result } = renderHook(() => useUnsaved(true));
  result.current(back);
  expect([h.asked, h.went]).toEqual([0, ['back']]);
});
