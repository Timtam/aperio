import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { occurrenceRow, type Filled } from '@aperio/shared';

import type { Task } from '../api/types';
import { aMonday, anEditor, opensAs } from '@aperio/shared/testing/eventForm';
import { offered } from '@aperio/shared/testing/invitationSend';
import { asks, refused, words } from '@aperio/shared/testing/removals';

const h = vi.hoisted(() => ({
  /** What the host answers to opening an editor. */
  opens: vi.fn<[unknown], unknown>(),
  /** What it answers to asking for the invitation of one. */
  invites: vi.fn<[], unknown>(),
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (command: string, taken: unknown) => {
    if (command === 'invitation_of') return h.invites();
    return command === 'open_event' ? h.opens(taken) : null;
  },
}));

import { DialogStateProvider } from './DialogState';
import type { DialogStateValue } from './DialogState';
import { useDialogState } from './dialogStateContext';

const EVENT = aMonday({ id: 'series' });
const SLOT = '2026-11-23T08:00:00.000Z';
/** An occurrence as a view draws it. */
const OCCURRENCE = occurrenceRow(EVENT, new Date(SLOT), new Date('2026-11-23T09:00:00Z'));
const HOW_MUCH = asks('scope', 'Wie viel?', {
  occurrence: 'Nur diesen Termin',
  series: 'Ganze Serie',
});

type Taken = { open: unknown; said: { answers: Record<string, string> } };
const taken = () => h.opens.mock.calls.map(([call]) => call as Taken);

/** The state of the dialogs, and a button to come from. */
function begin() {
  const held: { dialogs: DialogStateValue | null } = { dialogs: null };
  function Probe() {
    held.dialogs = useDialogState();
    return <button type="button">Termin</button>;
  }
  render(
    <DialogStateProvider>
      <Probe />
    </DialogStateProvider>,
  );
  const kinds = () => (held.dialogs!.frames ?? []).map(({ kind }) => kind);
  return { dialogs: () => held.dialogs!, kinds };
}
const settles = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const choose = async (label: string) => {
  const question = await screen.findByRole('dialog');
  fireEvent.click(within(question).getByRole('button', { name: label }));
  await settles();
};

beforeEach(() => {
  h.opens.mockReset().mockReturnValue(opensAs(anEditor(EVENT)));
});

describe('opening the editor of an event', () => {
  it('asks the host for the row that is shown, by its series and its place in it', async () => {
    const { dialogs, kinds } = begin();
    act(() => dialogs().openEventDialog(OCCURRENCE));
    await waitFor(() => expect(taken()).toHaveLength(1));
    await settles();
    expect(taken()[0].open).toEqual({
      opens: 'row',
      id: 'series',
      calendar_id: 'cal-1',
      at: SLOT,
    });
    expect(kinds()).toEqual(['event']);
    const { mode } = dialogs();
    expect(mode.kind === 'event' && 'form' in mode.editor).toBe(true);
  });

  it('asks first how much of a series is meant', async () => {
    h.opens.mockImplementation((call) =>
      'scope' in (call as Taken).said.answers ? opensAs(anEditor(EVENT)) : HOW_MUCH,
    );
    const { dialogs, kinds } = begin();
    act(() => dialogs().openEventDialog(OCCURRENCE));
    await screen.findByRole('dialog');
    expect(kinds()).toEqual([]);
    await choose('Ganze Serie');
    expect(taken().at(-1)!.said.answers).toEqual({ scope: 'series' });
    expect(kinds()).toEqual(['event']);
  });

  it('opens nothing where that is not said', async () => {
    h.opens.mockReturnValue(HOW_MUCH);
    const { dialogs, kinds } = begin();
    const opener = screen.getByRole('button', { name: 'Termin' });
    opener.focus();
    act(() => dialogs().openEventDialog(OCCURRENCE));
    await choose('Abbrechen');
    expect(kinds()).toEqual([]);
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });

  it('opens one, however often it is pressed', async () => {
    let answer = (_: unknown) => {};
    h.opens.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const { dialogs, kinds } = begin();
    act(() => dialogs().openEventDialog(EVENT));
    act(() => dialogs().openEventDialog(EVENT));
    await settles();
    expect(taken()).toHaveLength(1);
    answer(opensAs(anEditor(EVENT)));
    await settles();
    expect(kinds()).toEqual(['event']);
  });

  it.each([
    ['refuses', () => refused('Der Termin wurde nicht gefunden.')],
    [
      'fails',
      () => {
        throw new Error('Der Termin wurde nicht gefunden.');
      },
    ],
  ])('says why there is none where the host %s', async (_, answer) => {
    h.opens.mockImplementation(answer);
    const { dialogs } = begin();
    let filled: Filled | void;
    await act(async () => {
      filled = await dialogs().openEventEditor({ opens: 'new' });
    });
    const { mode } = dialogs();
    expect(mode.kind === 'notice' && mode.sentence).toMatch(/Der Termin wurde nicht gefunden\./);
    expect(filled!).toBe(false);
  });

  it('answers what there is to say of a form that was filled', async () => {
    h.opens.mockReturnValue(opensAs(anEditor(EVENT), words('Der Kalender bleibt.')));
    const { dialogs } = begin();
    let filled: Filled | void;
    await act(async () => {
      filled = await dialogs().openEventEditor({ opens: 'new' });
    });
    expect(filled!).toBe('Der Kalender bleibt.');
  });
});

describe('sending the invitation of an event', () => {
  it('is asked about once, however often it is pressed', async () => {
    let answer = (_: unknown) => {};
    h.invites.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const { dialogs, kinds } = begin();
    act(() => void dialogs().askForInvitation(EVENT));
    act(() => void dialogs().askForInvitation(EVENT));
    await settles();
    answer({ step: 'done', ...offered('Jetzt verschicken?') });
    await settles();
    expect(kinds()).toEqual(['sendInvitation']);
    // It can be asked for again once that one is closed.
    act(() => dialogs().close());
    h.invites.mockReturnValue(refused('Der Termin ist weg.'));
    act(() => void dialogs().askForInvitation(EVENT));
    await settles();
    expect(kinds()).toEqual(['notice']);
  });
});

describe('an editor another dialog goes on in', () => {
  it('takes its place', async () => {
    const { dialogs, kinds } = begin();
    act(() => dialogs().openQuickAdd());
    await act(async () => {
      await dialogs().openEventEditor({ opens: 'new' }, { replace: true });
    });
    expect(kinds()).toEqual(['event']);
  });

  it('does not come once that one was closed', async () => {
    let answer = (_: unknown) => {};
    h.opens.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const { dialogs, kinds } = begin();
    act(() => dialogs().openQuickAdd());
    let opening: Promise<Filled>;
    act(() => {
      opening = dialogs().openEventEditor({ opens: 'new' }, { replace: true });
    });
    act(() => dialogs().close());
    answer(opensAs(anEditor(EVENT)));
    await act(async () => expect(await opening).toBe(false));
    expect(kinds()).toEqual([]);
  });

  it('comes on top of the review of the day, which is there again after it', async () => {
    const { dialogs, kinds } = begin();
    act(() => dialogs().openDayStartReview('the pass said'));
    act(() => dialogs().openEventDialog(EVENT));
    await settles();
    expect(kinds()).toEqual(['dayStartReview', 'event']);
    act(() => dialogs().close());
    const { mode } = dialogs();
    expect(mode.kind === 'dayStartReview' && mode.lead).toBe('the pass said');
  });
});

/**
 * Every open frame, not only the top one: the day-start pass leaves alone a
 * task whose editor waits under a write's wait (`silentBatchDeps`).
 */
describe('DialogState frames', () => {
  it("names the editor under a write's wait too", async () => {
    let dialog: ReturnType<typeof useDialogState> | null = null;
    function Frames() {
      dialog = useDialogState();
      return (
        <span data-testid="frames">
          {(dialog.frames ?? []).map((frame) => frame.kind).join(',')}
        </span>
      );
    }
    render(
      <DialogStateProvider>
        <Frames />
      </DialogStateProvider>,
    );
    act(() => dialog!.openTaskDialog({ id: 't1', list_id: 'l1' } as Task));
    let release = () => {};
    let waited: Promise<unknown> = Promise.resolve();
    act(() => {
      waited = dialog!.stepWriteWait(() => 'failed')(
        true,
        () =>
          new Promise((resolve) => {
            release = () => resolve(null);
          }),
      );
    });
    expect(screen.getByTestId('frames').textContent).toBe('task,stepWrite');
    await act(async () => {
      release();
      await waited;
    });
    expect(screen.getByTestId('frames').textContent).toBe('task');
  });
});
