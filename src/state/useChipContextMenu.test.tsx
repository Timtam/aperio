import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { writeFailedSaid, type EventOffer, type EventOffers } from '@aperio/shared';

import type { TaskList } from '../api/types';
import i18n from '../i18n';
import { anEvent, aTask } from '@aperio/shared/testing/items';
import { words } from '@aperio/shared/testing/removals';
import { storedSettings } from '../testing/settings';
import { askedFor, done } from '@aperio/shared/testing/taskActions';

/**
 * The menu of an event or a task: what the core offers, in its order, and what each entry
 * does here. What a row offers is tested in `cal_core::row_offers`, a colour given in
 * `aperio_host::calls::events`.
 */

const { invoke, announced, opened, picked, answers } = vi.hoisted(() => ({
  invoke: vi.fn<[string, unknown?], Promise<unknown>>(),
  announced: [] as string[],
  /** Each dialog that opened, by its name and what for. */
  opened: [] as unknown[][],
  /** The entry the native menu answers with. */
  picked: { current: null as string | null },
  /** What the host answers to a call. */
  answers: {} as Record<string, () => unknown>,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => void announced.push(message),
}));
const invalidateData = vi.hoisted(() => vi.fn());
vi.mock('./dialogStateContext', () => {
  const opens = (name: string) => (what: unknown) => void opened.push([name, what]);
  const dialogs = {
    openEventDialog: opens('event'),
    openTaskDialog: opens('task'),
    openMoveCopy: opens('move or copy'),
    openEventGroup: opens('group'),
    askForInvitation: opens('invitation'),
    openPlanTask: opens('plan'),
    invalidateData,
  };
  return { useDialogState: () => dialogs };
});
const LIST = { id: 'L1', name: 'Haushalt', read_only: false } as TaskList;
const READ_ONLY = { ...LIST, id: 'L2', read_only: true };
const STORE = {
  colorLabels: [
    { id: 'blue', name: 'Blau', ad_hoc: false },
    { id: 'own', name: '#123456', ad_hoc: true },
  ],
  calendars: [],
  taskLists: [LIST, READ_ONLY],
};
vi.mock('./calendarStoreContext', () => ({ useCalendarStore: () => STORE }));

import { useChipContextMenu } from './useChipContextMenu';

const EVENT = anEvent({ color_label: 'blue' });
const TASK = aTask({ list_id: 'L1', priority: 'high' });

const offering = (...can: EventOffer[]): EventOffers => ({ join: null, can });

beforeEach(async () => {
  invoke.mockImplementation(async (command) =>
    command === 'show_context_menu' ? picked.current : (answers[command]?.() ?? null),
  );
  await storedSettings({ priorityScale: 'two' });
});
afterEach(() => {
  invoke.mockReset();
  invalidateData.mockClear();
  announced.length = 0;
  opened.length = 0;
  picked.current = null;
  for (const call of Object.keys(answers)) delete answers[call];
});

interface Entry {
  kind?: string;
  id?: string;
  label?: string;
  checked?: boolean;
  items?: Entry[];
}
/** The menu shown last. */
const menu = (): Entry[] => {
  const shown = invoke.mock.calls.filter(([command]) => command === 'show_context_menu');
  return (shown[shown.length - 1][1] as { request: { items: Entry[] } }).request.items;
};
const labels = () => menu().map(({ kind, label }) => (kind === 'separator' ? '-' : label));
const calls = (command: string) => invoke.mock.calls.filter(([name]) => name === command);

type Options = Parameters<typeof useChipContextMenu>[0];
async function onEvent(entry: string | null, offers: EventOffers, options?: Options) {
  picked.current = entry;
  const { result } = renderHook(() => useChipContextMenu(options));
  await act(() => result.current.openForEvent(EVENT, offers));
}
async function onTask(entry: string | null, task = TASK, options?: Options) {
  picked.current = entry;
  const { result } = renderHook(() => useChipContextMenu(options));
  await act(() => result.current.openForTask(task));
}

describe('the menu of an event', () => {
  it('names what is offered, in its order', async () => {
    const join = { url: 'https://zoom.us/j/1', label: words('Zoom-Meeting beitreten')[0] };
    await onEvent(null, { join, can: ['view', 'copy', 'manage_group', 'colour'] });
    expect(labels()).toEqual([
      'Zoom-Meeting beitreten',
      '-',
      ...['view', 'copyTo', 'manageGroup', 'color'].map((word) => i18n.t(`chipMenu.${word}`)),
    ]);
    // A colour of its own has no name, and is given in the editor.
    const colours = menu().at(-1)?.items;
    expect(colours?.map(({ label, checked }) => [label, checked])).toEqual([
      [i18n.t('chipMenu.colorNone'), false],
      ['Blau', true],
    ]);
  });

  it('does each of it where it belongs', async () => {
    const does = {
      requestDelete: vi.fn(),
      requestDuplicate: vi.fn(),
    };
    for (const entry of [
      ...(['edit', 'view', 'move', 'copy', 'group', 'manage_group', 'send_invitation'] as const),
      ...(['duplicate', 'delete', 'cancel_notify', 'cancel_silent'] as const),
    ]) {
      await onEvent(entry, offering(entry), does);
    }
    const moveOrCopy = (defaultMode: string) => ({ kind: 'event', event: EVENT, defaultMode });
    expect(opened).toEqual([
      ['event', EVENT],
      ['event', EVENT],
      ['move or copy', moveOrCopy('move')],
      ['move or copy', moveOrCopy('copy')],
      ['group', EVENT],
      ['group', EVENT],
      ['invitation', EVENT],
    ]);
    expect(does.requestDuplicate.mock.calls).toEqual([[EVENT]]);
    // The view asks before it deletes; what the entry says of the guests is no question.
    expect(does.requestDelete.mock.calls).toEqual([[EVENT], [EVENT, true], [EVENT, false]]);
    expect(announced).toEqual([]);
  });

  it('gives a colour, says so and reads the view again, also where it failed', async () => {
    answers.colour_event = () => ({ said: words('Farbe gesetzt.'), stands: 'whole' });
    await onEvent('colour:', offering('colour'));
    expect(calls('colour_event').at(-1)?.[1]).toEqual({
      colouring: { event: EVENT, label: null },
    });
    expect(announced).toEqual(['Farbe gesetzt.']);
    expect(invalidateData).toHaveBeenCalledTimes(1);

    const lost = { code: 'network', message: 'connection reset' };
    answers.colour_event = () => {
      throw lost;
    };
    await onEvent('colour:blue', offering('colour'));
    const t = (key: string, values?: Record<string, unknown>) => String(i18n.t(key, values));
    expect(announced.at(-1)).toBe(writeFailedSaid(lost, t));
    expect(invalidateData).toHaveBeenCalledTimes(2);
  });

  it('gives it to the series of an occurrence', async () => {
    answers.colour_event = () => ({ said: words(''), stands: 'whole' });
    const occurrence = { ...EVENT, id: `${EVENT.id}@${EVENT.start}`, series_id: EVENT.id };
    picked.current = 'colour:blue';
    const { result } = renderHook(() => useChipContextMenu());
    await act(() => result.current.openForEvent(occurrence, offering('colour')));
    expect(calls('colour_event')[0][1]).toMatchObject({ colouring: { event: { id: EVENT.id } } });
  });
});

describe('the menu of a task', () => {
  it('names what is offered, and less where its list is only to read', async () => {
    await onTask(null);
    expect(labels()).toEqual([
      ...['edit', 'plan', 'duplicate', 'status', 'important', 'moveTo', 'copyTo'].map((word) =>
        i18n.t(`chipMenu.${word}`),
      ),
      '-',
      i18n.t('chipMenu.delete'),
    ]);
    expect(menu().find(({ label }) => label === i18n.t('chipMenu.important'))?.checked).toBe(true);
    await onTask(null, { ...TASK, list_id: 'L2' });
    expect(labels()).toEqual(['edit', 'copyTo'].map((word) => i18n.t(`chipMenu.${word}`)));
  });

  it('does each of it where it belongs', async () => {
    answers.change_task_status = () => done('Erledigt.');
    answers.change_task = () => done('Geändert.');
    const requestTaskDelete = vi.fn();
    for (const entry of ['edit', 'plan', 'move', 'copy', 'delete']) {
      await onTask(entry, TASK, { requestTaskDelete });
    }
    const moveOrCopy = (defaultMode: string) => ({ kind: 'task', task: TASK, defaultMode });
    expect(opened).toEqual([
      ['task', TASK],
      ['plan', TASK],
      ['move or copy', moveOrCopy('move')],
      ['move or copy', moveOrCopy('copy')],
    ]);
    expect(requestTaskDelete.mock.calls).toEqual([[TASK]]);

    await onTask('status:completed');
    expect(askedFor(calls('change_task_status')[0][1]).change.status).toBe('completed');
    // The check mark stands: picked again, it is taken away.
    await onTask('priority:medium');
    await onTask('bring_back', { ...TASK, resurface_date: '2026-07-01' });
    const changes = calls('change_task').map(([, payload]) => askedFor(payload).change);
    expect(changes).toMatchObject([
      { change: 'priority', to: 'medium' },
      { change: 'bring_back' },
    ]);
    expect(announced).toEqual(['Erledigt.', 'Geändert.', 'Geändert.']);
  });
});
