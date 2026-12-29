import { describe, expect, it } from 'vitest';

/**
 * Opening a screen on the phone from outside, such as by a tapped notification,
 * in a tab that holds what it brought back from the last session and was not
 * shown since (`mobile/src/navigation/restoredTab.ts`).
 */

/** Through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const RESTORED_TAB = '../../mobile/src/navigation/restoredTab';

interface Tab {
  name: string;
  key: string;
  params?: object;
  state?: { stale: boolean; index?: number; routes: object[] };
}
interface Tabs {
  stale: boolean;
  key?: string;
  index: number;
  routes: Tab[];
}
type OnRestoredTab = (
  noted: Tabs,
  mounted: Pick<Tabs, 'routes'> | undefined,
  tab: string,
  screen: { name: string; params?: object },
) => Tabs | null;

const { onRestoredTab } = (await import(/* @vite-ignore */ RESTORED_TAB)) as {
  onRestoredTab: OnRestoredTab;
};

const tasks: Tab = {
  name: 'TasksTab',
  key: 'one',
  state: { stale: false, index: 0, routes: [{ name: 'Tasks', key: 'a' }] },
};
const settings: Tab = {
  name: 'SettingsTab',
  key: 'two',
  params: { screen: 'Reminders', initial: false },
  state: { stale: true, index: 0, routes: [{ name: 'Settings', key: 'b' }] },
};
const noted: Tabs = { stale: false, index: 0, routes: [tasks, settings] };
/** What the navigation says of the tabs: nothing of one that is not mounted. */
const mounted = { routes: [tasks, { name: 'SettingsTab', key: 'two' }] };
const sheet = { name: 'PendingChangesSheet', params: { tapToken: 'tap' } };

describe('a screen in a tab that was not shown yet', () => {
  it('lies on top of what the tab held', () => {
    expect(onRestoredTab(noted, mounted, 'SettingsTab', sheet)).toEqual({
      stale: true,
      index: 1,
      routes: [
        tasks,
        {
          name: 'SettingsTab',
          key: 'two',
          params: undefined,
          state: { routes: [{ name: 'Settings', key: 'b' }, sheet] },
        },
      ],
    });
  });

  it('is not laid there twice', () => {
    const held = { stale: true, routes: [{ name: 'Settings', key: 'b' }, { ...sheet, key: 'c' }] };
    const open = { ...noted, routes: [tasks, { ...settings, state: held }] };
    const again = onRestoredTab(open, mounted, 'SettingsTab', sheet);
    expect(again?.index).toBe(1);
    expect(again?.routes[1].state).toEqual({ routes: held.routes });
    const another = { ...sheet, params: { tapToken: 'another' } };
    const two = onRestoredTab(open, mounted, 'SettingsTab', another);
    expect(two?.routes[1].state).toEqual({ routes: [...held.routes, another] });
  });

  it('is left to the navigation where the tab is mounted, or held nothing', () => {
    expect(onRestoredTab(noted, noted, 'SettingsTab', sheet)).toBeNull();
    expect(onRestoredTab(noted, mounted, 'TasksTab', sheet)).toBeNull();
    const empty = { ...noted, routes: [tasks, { name: 'SettingsTab', key: 'two' }] };
    expect(onRestoredTab(empty, mounted, 'SettingsTab', sheet)).toBeNull();
    expect(onRestoredTab(noted, mounted, 'ContactsTab', sheet)).toBeNull();
  });
});
