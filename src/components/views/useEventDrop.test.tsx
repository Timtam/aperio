import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { Step } from '@aperio/shared';

import '../../api/host';
import { asksFirst, brought, droppedBy } from '@aperio/shared/testing/bringing';
import { anEvent } from '@aperio/shared/testing/items';
import { question } from '@aperio/shared/testing/taskActions';

const h = vi.hoisted(() => ({
  announce: vi.fn(),
  invoke: vi.fn<[string, unknown?], Promise<unknown>>(),
  dialogs: { invalidateData: vi.fn() },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => h.dialogs }));

import { useEventDrop } from './useEventDrop';

const CALL = anEvent({ id: 'p1', calendar_id: 'work', title: 'Call' });
const TUESDAY = {
  ...CALL,
  id: 'p1@2026-05-12T07:15:00.000Z',
  series_id: 'p1',
  occurrence_start: '2026-05-12T07:15:00.000Z',
};
/** How much of the series goes along. */
const ALONG = {
  ...question('along', 'Serientermin verschieben', 'series', 'Nur diesen Termin?'),
  then: { in_steps: false },
};

let drop: ReturnType<typeof useEventDrop>['dropEvent'];
function View() {
  const { dropEvent, questionDialog } = useEventDrop();
  drop = dropEvent;
  return <>{questionDialog}</>;
}

/** The host answers a drop with `answer`. */
const answers = (answer: (payload: unknown) => Step<unknown> | Promise<Step<unknown>>) =>
  h.invoke.mockImplementation(async (name, payload) =>
    name === 'drop_event' ? answer(payload) : null,
  );
const settled = (doing: () => void) =>
  act(async () => {
    doing();
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
const said = () => h.announce.mock.calls.map(([words]) => words as string);

beforeEach(() => {
  answers(() => brought('Verschoben.'));
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('an event dropped in the planners', () => {
  it('goes to where it was let go, and what became of it is said', async () => {
    render(<View />);
    await settled(() => drop(CALL, '2026-05-14', 630));
    expect(droppedBy(h.invoke.mock.calls)).toMatchObject([
      {
        event_id: 'p1',
        calendar_id: 'work',
        title: 'Call',
        occurrence: null,
        to: { day: '2026-05-14', minute: 630 },
      },
    ]);
    expect(said()).toEqual(['Verschoben.']);
    expect(h.dialogs.invalidateData).toHaveBeenCalled();
  });

  it('goes as the occurrence it is, once you said how much goes along', async () => {
    answers(asksFirst(ALONG, brought('Verschoben.')));
    render(<View />);
    await settled(() => drop(TUESDAY, '2026-05-14', null));
    expect(said()).toEqual([]);
    await settled(() => fireEvent.click(screen.getByRole('button', { name: 'Bestätigen' })));
    expect(droppedBy(h.invoke.mock.calls)).toMatchObject([
      { event_id: 'p1', occurrence: TUESDAY.occurrence_start, to: { minute: null } },
    ]);
    expect(said()).toEqual(['Verschoben.']);
  });

  it('stays without a word where it was let go where it is, or you changed your mind', async () => {
    answers(() => brought(''));
    render(<View />);
    await settled(() => drop(CALL, '2026-05-12', null));
    answers(asksFirst(ALONG, brought('Verschoben.')));
    await settled(() => drop(TUESDAY, '2026-05-14', null));
    await settled(() => fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' })));
    expect(said()).toEqual([]);
    expect(h.dialogs.invalidateData).not.toHaveBeenCalled();
  });

  it('waits for the one before it', async () => {
    let arrive = (): void => undefined;
    const slow = new Promise<void>((resolve) => {
      arrive = resolve;
    });
    answers(async () => {
      await slow;
      return brought('Verschoben.');
    });
    render(<View />);
    await settled(() => {
      drop(CALL, '2026-05-14', null);
      drop({ ...CALL, id: 'p2' }, '2026-05-15', null);
    });
    expect(droppedBy(h.invoke.mock.calls)).toHaveLength(1);
    await settled(arrive);
    expect(droppedBy(h.invoke.mock.calls).map((event) => event.event_id)).toEqual(['p1', 'p2']);
  });
});
