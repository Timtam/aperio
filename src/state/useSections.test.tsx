import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import {
  containerActions,
  hostTold,
  installHost,
  UNASKED,
  type ColorLabel,
  type HostDoor,
  type ListedSections,
  type Section,
  type Task,
} from '@aperio/shared';

import { useListedSections, useSectionColors, useSectionsOfTasks } from './useSections';

/** The sections of lists as a view shows them: read where they are shown, and again when
 *  they are others. */

const BUSY = { code: 'provider_busy', message: 'busy' };
const section = (id: string, more: Partial<Section> = {}): Section => ({
  id,
  list_id: 'L1',
  name: id,
  order: 0,
  color_label: null,
  ...more,
});
const taskIn = (list_id: string) => ({ id: `in ${list_id}`, list_id }) as Task;

let lists: Record<string, ListedSections> = {};
let asked: string[] = [];
let write: (name: string, taken: unknown) => unknown = () => null;
let before: HostDoor | null = null;

const holds = (list: string, ...sections: Section[]) => {
  lists = { ...lists, [list]: { sections, unread: null } };
};

beforeEach(() => {
  before = installHost(async (name, json) => {
    const taken = JSON.parse(json) as { list_id: string };
    if (name !== 'list_sections') {
      try {
        return JSON.stringify({ ok: write(name, taken) ?? null });
      } catch {
        return JSON.stringify({ error: BUSY });
      }
    }
    asked.push(taken.list_id);
    return JSON.stringify({ ok: lists[taken.list_id] ?? { sections: [], unread: null } });
  });
});
afterEach(() => {
  installHost(before);
  lists = {};
  asked = [];
  write = () => null;
});

const told = (container_id: string) =>
  act(async () =>
    hostTold({ kind: 'cache_updated', of: { scope: 'sections', account_id: 'acc', container_id } }),
  );

describe('the sections of a list', () => {
  it('are read once for all who show them, and again when they are others', async () => {
    holds('L1', section('a'));
    const first = renderHook(() => useListedSections('L1'));
    renderHook(() => useSectionsOfTasks([taskIn('L1'), taskIn('L2'), taskIn('L1')]));
    const names = () => first.result.current.value?.sections.map(({ name }) => name);
    await waitFor(() => expect(names()).toEqual(['a']));
    await waitFor(() => expect(asked).toEqual(['L1', 'L2']));

    holds('L1', section('a'), section('b'));
    await told('L2');
    await waitFor(() => expect(asked).toEqual(['L1', 'L2', 'L2']));
    expect(names()).toEqual(['a']);
    await told('L1');
    await waitFor(() => expect(names()).toEqual(['a', 'b']));
    expect(asked).toHaveLength(4);

    // Everything came anew: no list is named.
    await told('');
    await waitFor(() => expect(asked).toHaveLength(6));
  });

  it('are read again after a round that brought something', async () => {
    renderHook(() => useListedSections('L1'));
    await waitFor(() => expect(asked).toHaveLength(1));
    const round = (applied: number) =>
      act(async () => hostTold({ kind: 'sync_status', of: { report: { applied } } } as never));
    await round(0);
    expect(asked).toHaveLength(1);
    await round(2);
    expect(asked).toHaveLength(2);
  });

  it('are asked for again by the next to show them where the list was not read', async () => {
    lists = { L1: { sections: [], unread: BUSY } };
    const first = renderHook(() => useListedSections('L1'));
    await waitFor(() => expect(first.result.current.value?.unread).toEqual(BUSY));
    expect(asked).toHaveLength(1);
    holds('L1', section('a'));
    renderHook(() => useListedSections('L1'));
    await waitFor(() => expect(first.result.current.value?.unread).toBeNull());
    expect(asked).toHaveLength(2);
    // Read whole, it is asked for no more.
    renderHook(() => useListedSections('L1'));
    await act(async () => {});
    expect(asked).toHaveLength(2);
  });

  it('show what was written before the write is done', async () => {
    const { result } = renderHook(() => useListedSections('L1'));
    await waitFor(() => expect(result.current.loading).toBe(false));
    const { saveSection, removeSection } = containerActions((key) => key, 'de');
    write = (name) => {
      if (name === 'delete_section') {
        holds('L1');
        return { step: 'done', said: [], stands: 'whole' };
      }
      const made = section('new');
      holds('L1', made);
      return { said: [], stands: 'whole', section: made };
    };
    await act(async () => {
      const made = await saveSection({ list_id: 'L1', name: 'new' });
      expect(made.answer?.section?.id).toBe('new');
    });
    expect(result.current.value?.sections).toHaveLength(1);
    await act(async () => void (await removeSection(section('new'), UNASKED)));
    expect(result.current.value?.sections).toHaveLength(0);
  });

  it('are not read again for a write that failed', async () => {
    holds('L1', section('a'));
    const { result } = renderHook(() => useListedSections('L1'));
    await waitFor(() => expect(result.current.value?.sections).toHaveLength(1));
    write = () => {
      throw new Error('busy');
    };
    const { saveSection } = containerActions((key) => key, 'de');
    const told = await saveSection({ list_id: 'L1', before: section('a'), name: 'b' });
    expect(told.stands).toBe('nothing');
    expect(told.said).not.toBe('');
    expect(asked).toHaveLength(1);
  });
});

describe('the colours of sections', () => {
  it('are those of their labels, and follow them', async () => {
    holds('L1', section('a', { color_label: 'red' }), section('b'));
    const tasks = [taskIn('L1')];
    const labels = (hex: string) =>
      new Map<string, ColorLabel>([['red', { id: 'red', name: 'Rot', hex, ad_hoc: false }]]);
    const { result, rerender } = renderHook(({ by }) => useSectionColors(tasks, by), {
      initialProps: { by: labels('#ff0000') },
    });
    await waitFor(() => expect([...result.current]).toEqual([['a', '#ff0000']]));
    rerender({ by: labels('#aa0000') });
    expect([...result.current]).toEqual([['a', '#aa0000']]);
  });

  it('stay known on a page that has no tasks yet', async () => {
    holds('L1', section('a', { color_label: 'red' }));
    const red = { id: 'red', name: 'Rot', hex: '#ff0000', ad_hoc: false };
    const by = new Map<string, ColorLabel>([['red', red]]);
    const { result, rerender } = renderHook(({ tasks }) => useSectionColors(tasks, by), {
      initialProps: { tasks: [] as Task[] },
    });
    rerender({ tasks: [taskIn('L1')] });
    await waitFor(() => expect([...result.current]).toEqual([['a', '#ff0000']]));
    rerender({ tasks: [] });
    await act(async () => {});
    rerender({ tasks: [taskIn('L1')] });
    expect([...result.current]).toEqual([['a', '#ff0000']]);
  });
});
