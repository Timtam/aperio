import { describe, expect, it } from 'vitest';

/**
 * Whether a tapped notification finds the list of the pending changes open still
 * on the phone, or opens it anew (`mobile/src/navigation/sheetAgain.ts`).
 */

/** Through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const SHEET_AGAIN = '../../mobile/src/navigation/sheetAgain';

interface Route {
  name: string;
  key: string;
  params?: object;
}
interface Tabs {
  routes: { name: string; state?: { routes: Route[] } }[];
}
interface Shown {
  params: { tapToken: string };
  over: readonly string[];
}
type SheetAgain = (
  noted: Tabs | undefined,
  mounted: Tabs | undefined,
  tab: string,
  screen: string,
  token: string,
  shown: Shown | null,
  layered: boolean,
) => Shown;

const { sheetAgain } = (await import(/* @vite-ignore */ SHEET_AGAIN)) as {
  sheetAgain: SheetAgain;
};

const SHEET = 'PendingChangesSheet';
const root = { name: 'Settings', key: 'settings' };
const editor = { name: 'TaskEditor', key: 'editor' };
const sheet = { name: SHEET, key: 'sheet', params: { tapToken: 'old' } };

/** The tabs, with `tasks` open over the task list and `settings` in the settings. */
const tabs = (tasks: Route[], settings: Route[]): Tabs => ({
  routes: [
    { name: 'TasksTab', state: { routes: [{ name: 'Tasks', key: 'tasks' }, ...tasks] } },
    { name: 'ContactsTab' },
    { name: 'SettingsTab', state: { routes: settings } },
  ],
});
/** `at` with nothing on the screen of `tab` yet. */
const without = (at: Tabs, tab: string): Tabs => ({
  routes: at.routes.map((route) => (route.name === tab ? { name: tab } : route)),
});
/** The open sheet, as it was opened over `over` since the start. */
const over = (...keys: string[]): Shown => ({ params: { tapToken: 'old' }, over: keys });

const tap = (at: Tabs | undefined, layered: boolean, shown: Shown | null = null, mounted = at) =>
  sheetAgain(at, mounted, 'SettingsTab', SHEET, 'new', shown, layered);
const isNew = (...keys: string[]): Shown => ({ params: { tapToken: 'new' }, over: keys });

describe('the list a tapped notification opens', () => {
  it('is a new one where none is open, and knows what it lies over', () => {
    expect(tap(tabs([], [root]), true)).toEqual(isNew());
    expect(tap(tabs([editor], [root]), true)).toEqual(isNew('editor'));
    // The one below shows something else on top.
    const below = [root, sheet, { name: 'Conflicts', key: 'conflicts' }];
    expect(tap(tabs([], below), true)).toEqual(isNew());
    for (const empty of [undefined, { routes: [{ name: 'SettingsTab' }] }]) {
      expect(tap(empty, true)).toEqual(isNew());
    }
  });

  it('is the one that is open still', () => {
    for (const layered of [false, true]) {
      expect(tap(tabs([], [root, sheet]), layered, over()).params.tapToken).toBe('old');
      const above = tabs([editor], [root, sheet]);
      expect(tap(above, layered, over('editor')).params.tapToken).toBe('old');
      // The editor it lay over is closed.
      expect(tap(tabs([], [root, sheet]), layered, over('editor')).params.tapToken).toBe('old');
    }
  });

  it('is another one over an editor opened since, where sheets are layered', () => {
    const covered = tabs([editor], [root, sheet]);
    expect(tap(covered, true, over())).toEqual(isNew('editor'));
    expect(tap(covered, false, over()).params.tapToken).toBe('old');
  });

  it('comes to lie over what is open as its tab is shown for the first time', () => {
    const at = tabs([editor], [root, sheet]);
    const now = tap(at, true, null, without(at, 'SettingsTab'));
    expect(now).toEqual(over('editor'));
    // So it is on top still at the next tap.
    expect(tap(at, true, now)).toEqual(now);
  });

  it('lies under an editor its tab brought back later', () => {
    // The app started in the settings: nothing is known of what the sheet lies over.
    const at = tabs([editor], [root, sheet]);
    expect(tap(at, true, null, without(at, 'TasksTab')).params.tapToken).toBe('old');
    expect(tap(at, true)).toEqual(isNew('editor'));
    // What is known is of another sheet.
    const another = { params: { tapToken: 'closed' }, over: ['editor'] };
    expect(tap(at, true, another)).toEqual(isNew('editor'));
  });
});
