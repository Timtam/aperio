import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen, waitFor } from '@testing-library/react';
import { useEffect } from 'react';

// Mock the Tauri invoke entrypoint. The api/client module re-exports
// thin wrappers, so this is the only place we have to intercept.
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';
import { CalendarStoreProvider } from './CalendarStore';
import { useCalendarStore } from './calendarStoreContext';
import type { Section } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';

const invokeMock = invoke as unknown as ReturnType<typeof vi.fn>;

function setupInvoke(handlers: Record<string, unknown[]>) {
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd in handlers) {
      return Promise.resolve(handlers[cmd]);
    }
    return Promise.resolve([]);
  });
}

function Probe() {
  const store = useCalendarStore();
  return (
    <div>
      <span data-testid="cal-count">{store.calendars.length}</span>
      <span data-testid="cal-selected">
        {[...store.selectedCalendarIds].sort().join(',')}
      </span>
      <span data-testid="list-count">{store.taskLists.length}</span>
      <span data-testid="list-selected">
        {[...store.selectedTaskListIds].sort().join(',')}
      </span>
      <button type="button" onClick={() => store.toggleCalendar('a')}>
        toggle-a
      </button>
    </div>
  );
}

beforeEach(() => {
  invokeMock.mockReset();
  localStorage.clear();
});

afterEach(() => {
  localStorage.clear();
});

describe('CalendarStoreProvider', () => {
  it('loads calendars and task lists on mount', async () => {
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'Work', color: null, read_only: false, default_sound: null },
        { id: 'b', name: 'Home', color: null, read_only: false, default_sound: null },
      ],
      list_task_lists: [
        {
          id: 'L1',
          name: 'Inbox',
          color: null,
          default_sound: null,
          embedded_in_calendar: null,
          read_only: false,
        },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() => {
      expect(screen.getByTestId('cal-count').textContent).toBe('2');
      expect(screen.getByTestId('list-count').textContent).toBe('1');
    });
  });

  it('selects everything on first run', async () => {
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'A', color: null, read_only: false, default_sound: null },
        { id: 'b', name: 'B', color: null, read_only: false, default_sound: null },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() =>
      expect(screen.getByTestId('cal-selected').textContent).toBe('a,b'),
    );
  });

  it('preserves persisted selection across reloads', async () => {
    localStorage.setItem(
      'aperio.selection.v1',
      JSON.stringify({ calendars: ['a'], taskLists: [] }),
    );
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'A', color: null, read_only: false, default_sound: null },
        { id: 'b', name: 'B', color: null, read_only: false, default_sound: null },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() =>
      expect(screen.getByTestId('cal-selected').textContent).toBe('a'),
    );
  });

  it('reconciles selection when a calendar disappears', async () => {
    // Genuine removal: known + origin tracking present, and the owning
    // account still answers with content — only then is a missing id
    // dropped. (A missing id whose account is absent from the listing is
    // retained — cold listings are not removals; see selectionReconcile
    // unit tests.)
    localStorage.setItem(
      'aperio.selection.v1',
      JSON.stringify({
        calendars: ['a', 'gone'],
        taskLists: [],
        knownCalendarIds: ['a', 'gone'],
        calendarOrigins: { a: 'acc1', gone: 'acc1' },
      }),
    );
    setupInvoke({
      list_calendars: [
        {
          id: 'a',
          name: 'A',
          color: null,
          read_only: false,
          default_sound: null,
          account_id: 'acc1',
        },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() =>
      expect(screen.getByTestId('cal-selected').textContent).toBe('a'),
    );
  });

  it('auto-selects a newly-added calendar on the next refresh', async () => {
    // Seeded with one calendar already known + selected. A second
    // calendar appearing on a later refresh must auto-tick — that's
    // the "I added a new account and nothing showed up in the
    // sidebar" bug the known-tracking solves.
    localStorage.setItem(
      'aperio.selection.v1',
      JSON.stringify({
        calendars: ['a'],
        taskLists: [],
        knownCalendarIds: ['a'],
      }),
    );
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'A', color: null, read_only: false, default_sound: null },
        { id: 'b', name: 'B', color: null, read_only: false, default_sound: null },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() =>
      expect(screen.getByTestId('cal-selected').textContent).toBe('a,b'),
    );
  });

  it('respects an explicit untick: previously-known and unticked stays unticked', async () => {
    // The flip side of the previous test: 'b' is in known (the user
    // has seen it before) but NOT in calendars (user unticked it).
    // It must stay unticked on the next refresh even though it's
    // still present in the list — otherwise every refresh would
    // overrule the user's explicit choice.
    localStorage.setItem(
      'aperio.selection.v1',
      JSON.stringify({
        calendars: ['a'],
        taskLists: [],
        knownCalendarIds: ['a', 'b'],
      }),
    );
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'A', color: null, read_only: false, default_sound: null },
        { id: 'b', name: 'B', color: null, read_only: false, default_sound: null },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() =>
      expect(screen.getByTestId('cal-selected').textContent).toBe('a'),
    );
  });

  it('migrates pre-known-tracking localStorage without surprise-selecting', async () => {
    // Persisted blob is shaped the way the old reconciler wrote it:
    // a `calendars` selection list, but no `knownCalendarIds` field.
    // The upgrade path must freeze known to (selection ∪ list-ids)
    // so any currently-visible-but-unselected calendar stays
    // unselected — would otherwise look like a regression to
    // long-time users who had silently unticked some calendars
    // under the old "empty means select-everything" behaviour.
    localStorage.setItem(
      'aperio.selection.v1',
      JSON.stringify({ calendars: ['a'], taskLists: [] }),
    );
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'A', color: null, read_only: false, default_sound: null },
        { id: 'b', name: 'B', color: null, read_only: false, default_sound: null },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() =>
      expect(screen.getByTestId('cal-selected').textContent).toBe('a'),
    );
  });
});

/**
 * A section write that landed, and the read after it met a busy provider
 * (decision 277): what was written shows, and the write is not said as
 * failed. A plain read that fails still fails.
 */
describe('loadSections after a section write', () => {
  const busy = coreError(Facts.busy());
  const errands: Section = {
    id: 's0',
    list_id: 'L1',
    name: 'Besorgungen',
    order: 0,
    color_label: null,
  };
  const section: Section = {
    id: 's1',
    list_id: 'L1',
    name: 'Einkauf',
    order: 1,
    color_label: null,
  };

  function capture() {
    const seen: { store: ReturnType<typeof useCalendarStore> | null } = { store: null };
    function Capture() {
      seen.store = useCalendarStore();
      return (
        <>
          <span data-testid="sections">
            {seen.store.sectionsByList.L1 === undefined
              ? 'unread'
              : seen.store.sectionsByList.L1.map((s) => s.name).join(',')}
          </span>
          <span data-testid="written">
            {(seen.store.sectionsWritten.L1 ?? []).map((s) => s.name).join(',')}
          </span>
          <span data-testid="failed">{String('L1' in seen.store.sectionsReadFailure)}</span>
        </>
      );
    }
    render(
      <CalendarStoreProvider>
        <Capture />
      </CalendarStoreProvider>,
    );
    return seen;
  }

  it('shows what was written when the read after it fails', async () => {
    // The list was read once; the read after the write meets a busy provider.
    let reads = 0;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd !== 'read_sections') return Promise.resolve([]);
      reads += 1;
      return reads === 1 ? Promise.resolve([errands]) : Promise.reject(busy);
    });
    const seen = capture();
    await waitFor(() => expect(seen.store).not.toBeNull());
    await act(async () => {
      await seen.store!.loadSections('L1');
    });
    // The fallback says in the log what it did.
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    // A plain read that fails keeps what the earlier one found.
    await expect(seen.store!.loadSections('L1')).resolves.toEqual([errands]);
    expect(screen.getByTestId('failed').textContent).toBe('false');
    let shown: Section[] = [];
    await act(async () => {
      shown = await seen.store!.loadSections('L1', { upsert: section });
    });
    expect(shown.map((s) => s.id)).toEqual(['s0', 's1']);
    expect(screen.getByTestId('sections').textContent).toBe('Besorgungen,Einkauf');
    let after: Section[] = [];
    await act(async () => {
      after = await seen.store!.loadSections('L1', { remove: 's1' });
    });
    expect(after.map((s) => s.id)).toEqual(['s0']);
    expect(warn).toHaveBeenCalledTimes(3);
    warn.mockRestore();
  });

  it('keeps a list never read unread, with what was written apart', async () => {
    // Its first read met the busy provider: the written section alone must
    // not stand as the whole list — its other sections would never be read.
    // The picker that wrote it still shows it, and why the list is unread.
    let reads = 0;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd !== 'read_sections') return Promise.resolve([]);
      reads += 1;
      return reads < 3 ? Promise.reject(busy) : Promise.resolve([errands, section]);
    });
    const seen = capture();
    await waitFor(() => expect(seen.store).not.toBeNull());
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    let first: Section[] = [{} as Section];
    await act(async () => {
      first = await seen.store!.loadSections('L1');
    });
    expect(first).toEqual([]);
    expect(screen.getByTestId('failed').textContent).toBe('true');
    let shown: Section[] = [];
    await act(async () => {
      shown = await seen.store!.loadSections('L1', { upsert: section });
    });
    expect(shown.map((s) => s.id)).toEqual(['s1']);
    expect(screen.getByTestId('sections').textContent).toBe('unread');
    expect(screen.getByTestId('written').textContent).toBe('Einkauf');
    // The next read that works replaces both.
    await act(async () => {
      await seen.store!.loadSections('L1');
    });
    expect(screen.getByTestId('sections').textContent).toBe('Besorgungen,Einkauf');
    expect(screen.getByTestId('written').textContent).toBe('');
    expect(screen.getByTestId('failed').textContent).toBe('false');
    warn.mockRestore();
  });

  it('asks the provider fresh only for the read after a write', async () => {
    // While a wait the provider named holds the account, the host serves
    // the sections it keeps; the read after a write asks anyway (G2).
    const fresh: unknown[] = [];
    invokeMock.mockImplementation((cmd: string, args?: { fresh?: unknown }) => {
      if (cmd !== 'read_sections') return Promise.resolve([]);
      fresh.push(args?.fresh);
      return Promise.resolve([errands]);
    });
    const seen = capture();
    await waitFor(() => expect(seen.store).not.toBeNull());
    await act(async () => {
      await seen.store!.loadSections('L1');
    });
    await act(async () => {
      await seen.store!.loadSections('L1', { upsert: section });
    });
    // A colour stays on this device: the read after it waits like any other.
    await act(async () => {
      await seen.store!.loadSections('L1', {
        upsert: section,
        local: true,
      });
    });
    expect(fresh).toEqual([false, true, false]);
  });

  it('asks once for each list its views show, however often they ask', async () => {
    // Every arrival has the views ask again; what is on its way is not asked for
    // twice, as each read takes a turn at the provider (stage 4-4).
    const asked: string[] = [];
    const answers: Record<string, (rows: Section[]) => void> = {};
    invokeMock.mockImplementation((cmd: string, args?: { list_id?: string }) => {
      if (cmd !== 'read_sections') return Promise.resolve([]);
      const list = args?.list_id ?? '';
      asked.push(list);
      return new Promise((resolve, reject) => {
        answers[list] = (rows) => (rows.length > 0 ? resolve(rows) : reject(busy));
      });
    });
    const lists = ['L1', 'L2', 'L3'];
    const seen: { store: ReturnType<typeof useCalendarStore> | null } = { store: null };
    function View() {
      const store = useCalendarStore();
      seen.store = store;
      const { needSections } = store;
      useEffect(() => needSections(lists), [needSections]);
      return null;
    }
    render(
      <CalendarStoreProvider>
        <View />
        <View />
      </CalendarStoreProvider>,
    );
    expect(asked).toEqual(lists);
    const answer = (list: string, rows: Section[]) => act(async () => answers[list](rows));
    await answer('L1', [errands]);
    expect(seen.store?.sectionsByList.L1).toEqual([errands]);
    expect(asked).toEqual(lists);
    // One that failed is asked for again with the next arrival.
    await answer('L2', []);
    await answer('L3', [section]);
    expect(asked).toEqual([...lists, 'L2']);
    await answer('L2', [errands]);
    expect(Object.keys(seen.store?.sectionsByList ?? {}).sort()).toEqual(lists);
    expect(asked).toEqual([...lists, 'L2']);
  });

  it('asks nothing for a list whose adapter has no sections', async () => {
    // A held account would answer busy for a list it never read; there is
    // nothing to read (review round 1 of #345).
    const asked: string[] = [];
    invokeMock.mockImplementation((cmd: string, args?: { list_id?: string }) => {
      if (cmd === 'list_task_lists') {
        return Promise.resolve([
          { id: 'L1', name: 'Plain', task_capabilities: { sections: false } },
          { id: 'L2', name: 'Kanban', task_capabilities: { sections: true } },
        ]);
      }
      if (cmd !== 'read_sections') return Promise.resolve([]);
      asked.push(args?.list_id ?? '');
      return Promise.resolve([errands]);
    });
    const seen = capture();
    await waitFor(() => expect(seen.store?.taskLists.length).toBe(2));
    let plain: Section[] = [{} as Section];
    await act(async () => {
      plain = await seen.store!.loadSections('L1');
      await seen.store!.loadSections('L2');
    });
    expect(plain).toEqual([]);
    expect(screen.getByTestId('sections').textContent).toBe('');
    expect(asked).toEqual(['L2']);
  });
});
