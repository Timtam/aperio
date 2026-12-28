import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';

import i18n from '../i18n';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * "Duplicate" on an appointment in the phone's lists
 * (`mobile/src/state/useDuplicateEvent.ts`): the desktop's flow
 * (`eventDuplicate.test.ts`), with the question as a native pop-up. The phone
 * has no test runner of its own, so its hook runs here.
 */

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_HOOK = '../../mobile/src/state/useDuplicateEvent';
const PHONE_LISTS = '../../mobile/src/state/afterWrite';

const phone = vi.hoisted(() => ({
  alert: vi.fn(),
  waiting: [] as unknown[],
  getEventById: vi.fn(),
  getWholeSeries: vi.fn(),
  createEvent: vi.fn(),
  /** Settles once a pop-up may open. */
  inFront: () => Promise.resolve(false),
}));
const german = vi.hoisted(() => ({ t: (key: string) => key }));
const reactNative = vi.hoisted(() => () => ({
  Alert: { alert: phone.alert },
  Platform: { OS: 'ios' },
}));
vi.mock('react-native', reactNative);
vi.mock('../../mobile/node_modules/react-native', reactNative);
vi.mock('react-i18next', () => ({ useTranslation: () => german, initReactI18next: PLUGIN }));
vi.mock('../../mobile/node_modules/react-i18next', () => ({ useTranslation: () => german }));
vi.mock('../../mobile/src/api/calendar', () => ({
  getEventById: phone.getEventById,
  getWholeSeries: phone.getWholeSeries,
  createEvent: phone.createEvent,
  updateEvent: vi.fn(),
  detachOccurrence: vi.fn(),
}));
vi.mock('../../mobile/src/state/whenAlertCanShow', () => ({
  whenAlertCanShow: () => phone.inFront(),
}));
vi.mock('../../mobile/src/api/client', () => ({ updateTask: vi.fn() }));
vi.mock('../../mobile/src/api/accounts', () => ({
  listAccounts: () => Promise.resolve([{ id: 'google', display_name: 'Google' }]),
}));
vi.mock('../../mobile/src/api/pendingChanges', () => ({
  pendingChanges: () => Promise.resolve({ accounts: [], changes: phone.waiting }),
}));

const PLUGIN = vi.hoisted(() => ({ type: '3rdParty', init: () => {} }));

const SERIES = {
  id: 'e1',
  calendar_id: 'c1',
  title: 'Standup',
  start: '2026-06-01T09:00:00.000Z',
  end: '2026-06-01T09:30:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=DAILY;COUNT=10', exceptions: ['2026-06-05T09:00:00Z'] },
  reminders: [],
  attendees: [],
};
const CHANGED = {
  ...SERIES,
  id: 'e1::rid::2026-06-05T09:00:00Z',
  start: '2026-06-05T11:00:00.000Z',
  end: '2026-06-05T11:30:00.000Z',
  recurrence: null,
};
/** What the lists hand in: the 8 June occurrence, expanded. */
const OCCURRENCE = {
  ...SERIES,
  id: 'e1@2026-06-08T09:00:00.000Z',
  series_id: 'e1',
  occurrence_start: '2026-06-08T09:00:00.000Z',
  start: '2026-06-08T09:00:00.000Z',
  end: '2026-06-08T09:30:00.000Z',
};
const PLAIN = { id: 'c1', name: 'Arbeit', read_only: false };
const TAKES = {
  ...PLAIN,
  recurrence_capabilities: { deletions_in_steps: false, takes_changed_occurrences: true },
};

type After = {
  reload: () => void;
  written: (sentence: string) => void;
  failed: (message: string) => void;
};
type Hook = (calendars: unknown[], after: After) => (event: unknown) => void;
type Button = { text: string; style?: string; onPress?: () => void };

async function lists(calendar: unknown) {
  const { useDuplicateEvent } = (await import(/* @vite-ignore */ PHONE_HOOK)) as {
    useDuplicateEvent: Hook;
  };
  const { useAfterWrite } = (await import(/* @vite-ignore */ PHONE_LISTS)) as {
    useAfterWrite: (list: After) => After;
  };
  const list = { reload: vi.fn(), written: vi.fn(), failed: vi.fn() };
  const { result, rerender, unmount } = renderHook(
    (now: After) => useDuplicateEvent([calendar], useAfterWrite(now)),
    { initialProps: list },
  );
  return {
    ...list,
    duplicate: (event: unknown) => act(async () => result.current(event)),
    /** The list shows another week: it reads with another `reload`. */
    pages: () => {
      const reload = vi.fn();
      rerender({ ...list, reload });
      return reload;
    },
    leaves: unmount,
  };
}

/** A copy on its way, until it is answered. */
function onItsWay() {
  let answer: (event: unknown) => void = () => {};
  let refuse: (err: unknown) => void = () => {};
  phone.createEvent.mockReturnValue(
    new Promise((resolve, reject) => {
      answer = resolve;
      refuse = reject;
    }),
  );
  return {
    arrives: () => act(async () => answer({ ...SERIES, id: 'copy' })),
    fails: (err: unknown) => act(async () => refuse(err)),
  };
}

describe('useDuplicateEvent (phone)', () => {
  beforeEach(() => {
    german.t = i18n.getFixedT('de') as unknown as typeof german.t;
    phone.waiting = [];
    phone.inFront = () => Promise.resolve(false);
    phone.getEventById.mockResolvedValue(SERIES);
    phone.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [CHANGED] });
    phone.createEvent.mockResolvedValue({ ...SERIES, id: 'copy' });
  });
  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('duplicates the whole series from any of its rows, and says so', async () => {
    const { duplicate, written, failed, reload } = await lists(TAKES);
    await duplicate(OCCURRENCE);
    await waitFor(() => expect(written).toHaveBeenCalledTimes(1));
    expect(phone.alert).not.toHaveBeenCalled();
    // What was read for the question is what is written.
    expect(phone.getWholeSeries).toHaveBeenCalledTimes(1);
    expect(phone.createEvent).toHaveBeenCalledTimes(1);
    expect(phone.createEvent.mock.calls[0][0]).toMatchObject({
      calendar_id: 'c1',
      title: 'Standup',
      start: SERIES.start,
      recurrence: { rrule: 'FREQ=DAILY;COUNT=10' },
      changed_occurrences: [{ id: CHANGED.id, start: CHANGED.start }],
      may_wait: true,
    });
    expect(written.mock.calls[0][0]).toBe(
      i18n.getFixedT('de')('actions.duplicatedSeries', { title: 'Standup' }),
    );
    expect(reload).toHaveBeenCalledTimes(1);
    expect(failed).not.toHaveBeenCalled();
  });

  it('asks in a pop-up where the copy loses a changed occurrence', async () => {
    const { duplicate, written, failed } = await lists(PLAIN);
    await duplicate(OCCURRENCE);
    await waitFor(() => expect(phone.alert).toHaveBeenCalledTimes(1));
    expect(phone.createEvent).not.toHaveBeenCalled();
    const answers = () => phone.alert.mock.calls.at(-1)?.[2] as Button[];
    await act(async () => answers()[0].onPress?.());
    expect(phone.createEvent).not.toHaveBeenCalled();
    expect(written).not.toHaveBeenCalled();
    expect(failed).not.toHaveBeenCalled();

    // Answered with no, it can be pressed again.
    await duplicate(OCCURRENCE);
    await waitFor(() => expect(phone.alert).toHaveBeenCalledTimes(2));
    await act(async () => answers()[1].onPress?.());
    await waitFor(() => expect(written).toHaveBeenCalledTimes(1));
    expect(phone.createEvent).toHaveBeenCalledTimes(1);
  });

  it('opens a pop-up only once the app is in front', async () => {
    let comesBack: (waited: boolean) => void = () => {};
    const away = () => {
      phone.inFront = () => new Promise((resolve) => (comesBack = resolve));
    };
    const back = () => act(async () => comesBack(true));
    away();
    const { duplicate } = await lists(PLAIN);
    await duplicate(OCCURRENCE);
    await waitFor(() => expect(phone.getWholeSeries).toHaveBeenCalledTimes(1));
    expect(phone.alert).not.toHaveBeenCalled();
    await back();
    expect(phone.alert).toHaveBeenCalledTimes(1);

    // The one about a copy that may stand waits like the question.
    away();
    phone.createEvent.mockRejectedValue(coreError(Facts.createdMayStand('time')));
    await act(async () => (phone.alert.mock.calls[0][2] as Button[])[1].onPress?.());
    await waitFor(() => expect(phone.createEvent).toHaveBeenCalledTimes(1));
    expect(phone.alert).toHaveBeenCalledTimes(1);
    await back();
    expect(phone.alert).toHaveBeenCalledTimes(2);
  });

  it('writes once for two presses', async () => {
    const { duplicate, written } = await lists(TAKES);
    const copy = onItsWay();
    await duplicate(OCCURRENCE);
    await duplicate(OCCURRENCE);
    await copy.arrives();
    await waitFor(() => expect(written).toHaveBeenCalledTimes(1));
    expect(phone.createEvent).toHaveBeenCalledTimes(1);
  });

  it('reads the week the list shows by then, not the one it was pressed in', async () => {
    const { duplicate, pages, reload, written } = await lists(TAKES);
    const copy = onItsWay();
    await duplicate(OCCURRENCE);
    const reloadNow = pages();
    await copy.arrives();
    await waitFor(() => expect(written).toHaveBeenCalledTimes(1));
    expect(reloadNow).toHaveBeenCalledTimes(1);
    expect(reload).not.toHaveBeenCalled();
  });

  it('reaches the list a switch of the view put in its place', async () => {
    const day = await lists(TAKES);
    const copy = onItsWay();
    await day.duplicate(OCCURRENCE);
    day.leaves();
    const week = await lists(TAKES);
    // Still one at a time.
    await week.duplicate(OCCURRENCE);
    await copy.fails(coreError(Facts.busy()));
    await waitFor(() => expect(week.failed).toHaveBeenCalledTimes(1));
    expect(phone.createEvent).toHaveBeenCalledTimes(1);
    expect(week.reload).toHaveBeenCalledTimes(1);
    expect(day.failed).not.toHaveBeenCalled();
    expect(day.reload).not.toHaveBeenCalled();
  });

  it('tells the list it was pressed in, while both are there', async () => {
    const agenda = await lists(TAKES);
    const week = await lists(TAKES);
    await agenda.duplicate(OCCURRENCE);
    await waitFor(() => expect(agenda.written).toHaveBeenCalledTimes(1));
    expect(week.written).not.toHaveBeenCalled();
    expect(agenda.reload).toHaveBeenCalledTimes(1);
    expect(week.reload).toHaveBeenCalledTimes(1);
  });

  it('says a copy that may stand in a pop-up, to be closed', async () => {
    const { duplicate, failed, reload } = await lists(TAKES);
    phone.createEvent.mockRejectedValue(coreError(Facts.createdMayStand('time')));
    await duplicate(OCCURRENCE);
    await waitFor(() => expect(phone.alert).toHaveBeenCalledTimes(1));
    const said = i18n.getFixedT('de');
    expect(phone.alert.mock.calls[0].slice(0, 3)).toEqual([
      'Standup',
      said('actions.copyMayStand', { title: 'Standup' }),
      [{ text: said('dialogs.close'), style: 'cancel' }],
    ]);
    expect(failed).not.toHaveBeenCalled();
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it('says why it failed, and refuses in a read-only calendar without reading', async () => {
    phone.getEventById.mockResolvedValue(null);
    const gone = await lists(TAKES);
    await gone.duplicate(OCCURRENCE);
    await waitFor(() => expect(gone.failed).toHaveBeenCalledTimes(1));
    expect(gone.failed.mock.calls[0][0]).toBe(
      i18n.getFixedT('de')('dialogs.event.seriesLoadFailed', { title: 'Standup' }),
    );
    phone.getEventById.mockClear();

    const held = await lists({ ...TAKES, read_only: true });
    await held.duplicate(OCCURRENCE);
    expect(held.failed.mock.calls).toEqual([
      [i18n.getFixedT('de')('views.readOnlyCalendar.duplicateRefused', { title: 'Standup' })],
    ]);
    expect(phone.getEventById).not.toHaveBeenCalled();
    expect(phone.createEvent).not.toHaveBeenCalled();
  });
});
