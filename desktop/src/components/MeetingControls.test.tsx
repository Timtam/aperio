import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  onSavedEventIdChange,
  type EditScope,
  type MeetingChanged,
  type MeetingShown,
  type Step,
} from '@aperio/shared';

import { ToastContext } from '../state/toastContext';
import { anEvent } from '@aperio/shared/testing/items';
import { meetingDone, there, toMake } from '@aperio/shared/testing/meetings';
import { asks, words } from '@aperio/shared/testing/removals';

/** The meeting of an event in its editor. What is offered, asked and said is tested in
 *  `host_core::event_meetings`. */

const h = vi.hoisted(() => ({ invoke: vi.fn(), announced: [] as string[] }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => void h.announced.push(text),
}));
import '../api/host';
import { MeetingControls, type MeetingControlsProps } from './MeetingControls';

type Changed = Step<MeetingChanged>;
interface Host {
  shown: MeetingShown | null;
  looks?: boolean;
  /** What the accounts know of it. */
  found?: () => Promise<MeetingShown>;
  change?: (payload: Asked) => Changed | Promise<Changed>;
}
interface Asked {
  on: { event_id: string; scope: EditScope };
  act: { does: string };
  said: { answers: Record<string, string>; go: boolean };
}

const answersOf = (host: Host) => (command: string, payload: unknown) => {
  if (command === 'event_meeting') return { shown: host.shown, looks: host.looks ?? false };
  if (command === 'look_for_meeting') return host.found?.();
  if (command === 'change_meeting') return host.change?.(payload as Asked);
  throw new Error(command);
};
const calls = (name: string) =>
  h.invoke.mock.calls.filter(([command]) => command === name).map(([, it]) => it as Asked);
/** An answer that comes when the test says so. */
function late<T>() {
  let come: (answer: T) => void = () => {};
  const answer = new Promise<T>((resolve) => (come = resolve));
  return { answer, come: (it: T) => act(async () => come(it)) };
}
const button = (name: string) => screen.getByRole('button', { name });
const press = (name: string) => {
  button(name).focus();
  fireEvent.click(button(name));
};

const stored = (id = 'e1'): MeetingControlsProps['on'] => ({
  opens: 'stored',
  shown: anEvent({ id, title: 'Planung' }),
  slot: null,
  series: null,
  is_scope_asked: false,
  knows_private: true,
});

afterEach(() => {
  h.invoke.mockReset();
  h.announced.length = 0;
});

async function show(host: Host, more: Partial<MeetingControlsProps> = {}) {
  h.invoke.mockImplementation(async (command, payload) => answersOf(host)(command, payload));
  const onLinked = vi.fn();
  const showToast = vi.fn();
  /** What the person answers. */
  const answer = vi.fn(async (): Promise<string | null> => 'yes');
  const begin = () => ({ ask: answer, done: () => {} });
  const page = (props: Partial<MeetingControlsProps>) => (
    <ToastContext.Provider value={{ showToast, dismissToast: () => {} }}>
      <MeetingControls on={stored()} scope="series" begin={begin} onLinked={onLinked} {...props} />
      <input aria-label="Titel" />
    </ToastContext.Provider>
  );
  const { rerender, unmount } = render(page(more));
  await act(async () => {});
  return {
    onLinked,
    showToast,
    answer,
    unmount,
    becomes: (props: Partial<MeetingControlsProps>) =>
      act(async () => rerender(page({ ...more, ...props }))),
  };
}

describe('making a meeting', () => {
  it('hands on the event with its link, says so, and goes on at what is there then', async () => {
    const event = anEvent({ location: 'https://x/m-1' });
    const made = meetingDone('Meeting angelegt.', { event, shown: there() });
    const { onLinked, showToast } = await show({ shown: toMake(), change: () => made });
    press('Meeting erzeugen');
    await waitFor(() => expect(button('Meeting entfernen')).toHaveFocus());
    expect(calls('change_meeting')).toEqual([
      {
        on: { event_id: 'e1', calendar_id: event.calendar_id, slot: null, scope: 'series' },
        act: { does: 'make', account_id: 'vc', room: false, language: 'de' },
        said: { answers: {}, go: false },
        language: 'de',
      },
    ]);
    expect(onLinked.mock.calls).toEqual([[event, false]]);
    expect(h.announced).toEqual(['Meeting angelegt.']);
    expect(showToast).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: 'Meeting erzeugen' })).toBeNull();
  });

  it('takes the account, the room and the language chosen', async () => {
    const accounts = [
      { id: 'vc', name: 'Webex' },
      { id: 'work', name: 'Arbeit' },
    ];
    await show({ shown: toMake({ accounts }), change: () => meetingDone('Verlinkt.') });
    const choose = (name: string, value: string) =>
      fireEvent.change(screen.getByLabelText(name), { target: { value } });
    choose('Konto für das Meeting', 'work');
    choose('Sprache der Einladung', 'en');
    press('Persönlichen Raum verlinken');
    await waitFor(() => expect(calls('change_meeting')).toHaveLength(1));
    const does = { does: 'make', account_id: 'work', room: true, language: 'en' };
    expect(calls('change_meeting')[0].act).toEqual(does);
  });

  it('happens once, however often the button is pressed, and keeps the focus on it', async () => {
    const { answer, come } = late<Changed>();
    await show({ shown: toMake(), change: () => answer });
    press('Meeting erzeugen');
    fireEvent.click(button('Meeting erzeugen'));
    await act(async () => {});
    expect(button('Meeting erzeugen')).toHaveAttribute('aria-disabled', 'true');
    expect(button('Meeting erzeugen')).toHaveFocus();
    fireEvent.click(button('Persönlichen Raum verlinken'));
    await come(meetingDone('Meeting angelegt.', { shown: there() }));
    expect(calls('change_meeting')).toHaveLength(1);
  });

  it('waits until it is known whether there is one already', async () => {
    const { answer, come } = late<MeetingShown>();
    const [waits] = words('Aperio sieht nach, ob es schon ein Meeting gibt.');
    await show({ shown: toMake({ waits }), looks: true, found: () => answer });
    expect(button('Meeting erzeugen')).toHaveAttribute('aria-disabled', 'true');
    expect(button('Meeting erzeugen')).toHaveAccessibleDescription(/^Aperio sieht nach/);
    press('Meeting erzeugen');
    expect(calls('change_meeting')).toEqual([]);
    await come(toMake());
    expect(button('Meeting erzeugen')).not.toHaveAttribute('aria-disabled');
    // It is the same button: nobody who waited on it is thrown off.
    expect(button('Meeting erzeugen')).toHaveFocus();
  });

  it('says why it cannot be made yet, and offers none', async () => {
    const [why] = words('Speichere den Termin zuerst.');
    await show({ shown: { is: 'not_yet', why } }, { on: { ...stored(), opens: 'new' } as never });
    expect(screen.getByText('Speichere den Termin zuerst.').tabIndex).toBe(0);
    expect(screen.queryByRole('button')).toBeNull();
    expect(calls('event_meeting')).toEqual([{ on: null, language: 'de' }]);
  });

  it('is not there at all where no account makes any', async () => {
    await show({ shown: null });
    expect(screen.queryByRole('button')).toBeNull();
  });
});

describe('a meeting made after another was removed', () => {
  it('begins with the account and the language chosen before', async () => {
    const accounts = [
      { id: 'vc', name: 'Webex' },
      { id: 'work', name: 'Arbeit' },
    ];
    const offered = toMake({ accounts });
    const change = ({ act }: Asked) =>
      meetingDone('Ist so.', { shown: act.does === 'make' ? there() : offered });
    await show({ shown: offered, change });
    const field = (name: string) => screen.getByLabelText<HTMLSelectElement>(name);
    fireEvent.change(field('Konto für das Meeting'), { target: { value: 'work' } });
    fireEvent.change(field('Sprache der Einladung'), { target: { value: 'en' } });
    press('Meeting erzeugen');
    await waitFor(() => expect(button('Meeting entfernen')).toHaveFocus());
    press('Meeting entfernen');
    await waitFor(() => expect(button('Meeting erzeugen')).toHaveFocus());
    expect(field('Konto für das Meeting').value).toBe('work');
    expect(field('Sprache der Einladung').value).toBe('en');
  });
});

describe('what went wrong with a meeting', () => {
  const failed = (more: Partial<MeetingChanged> = {}) =>
    meetingDone('Das Meeting konnte nicht bearbeitet werden: kaputt', {
      stands: 'nothing',
      ...more,
    });

  it('is said and shown, until it is tried again', async () => {
    const { answer, come } = late<Changed>();
    const change = vi.fn<[Asked], Changed | Promise<Changed>>();
    change.mockReturnValueOnce(failed()).mockReturnValueOnce(answer);
    const { showToast } = await show({ shown: toMake(), change });
    press('Meeting erzeugen');
    const line = 'Das Meeting konnte nicht bearbeitet werden: kaputt';
    expect(await screen.findByText(line)).toBeInTheDocument();
    expect(h.announced).toEqual([line]);
    expect(showToast).not.toHaveBeenCalled();
    press('Meeting erzeugen');
    await act(async () => {});
    expect(screen.queryByText(line)).toBeNull();
    await come(meetingDone('Meeting angelegt.', { shown: there() }));
    expect(button('Meeting entfernen')).toHaveFocus();
  });

  it('is a message of its own once the editor is closed', async () => {
    const { answer, come } = late<Changed>();
    const { unmount, showToast } = await show({ shown: toMake(), change: () => answer });
    press('Meeting erzeugen');
    unmount();
    await come(failed());
    const [message] = h.announced;
    expect(message).toMatch(/^Das Meeting konnte nicht/);
    expect(showToast.mock.calls).toEqual([[{ message, announced: true, durationMs: 0 }]]);
  });

  it('is never shown at another event', async () => {
    const { answer, come } = late<Changed>();
    const { becomes, showToast } = await show({ shown: toMake(), change: () => answer });
    press('Meeting erzeugen');
    await becomes({ on: stored('e2') });
    await come(failed({ shown: there() }));
    expect(screen.queryByText(/^Das Meeting konnte nicht/)).toBeNull();
    expect(button('Meeting erzeugen')).toBeInTheDocument();
    expect(showToast).toHaveBeenCalledTimes(1);
  });
});

describe('removing a meeting', () => {
  const REMOVED = meetingDone('Meeting entfernt.', { shown: toMake() });
  const asksOnce = ({ said }: Asked): Changed =>
    said.go
      ? REMOVED
      : { ...asks('sure', 'Meeting entfernen?', { yes: '!Entfernen' }), then: { in_steps: false } };

  it('is asked about first, and nothing happens without a yes', async () => {
    const { answer } = await show({ shown: there(), change: asksOnce });
    answer.mockResolvedValueOnce(null);
    press('Meeting entfernen');
    await act(async () => {});
    expect(calls('change_meeting').map(({ said }) => said.go)).toEqual([false]);
    expect(h.announced).toEqual([]);
    expect(button('Meeting entfernen')).not.toHaveAttribute('aria-disabled');

    press('Meeting entfernen');
    await waitFor(() => expect(button('Meeting erzeugen')).toHaveFocus());
    expect(calls('change_meeting').at(-1)!.said).toEqual({ answers: { sure: 'yes' }, go: true });
    expect(h.announced).toEqual(['Meeting entfernt.']);
  });

  it('leaves the focus where the person moved it meanwhile', async () => {
    const { answer, come } = late<Changed>();
    await show({
      shown: there(),
      change: (asked) => (asked.said.go ? answer : asksOnce(asked)),
    });
    press('Meeting entfernen');
    await act(async () => {});
    screen.getByLabelText('Titel').focus();
    await come(REMOVED);
    expect(button('Meeting erzeugen')).toBeInTheDocument();
    expect(screen.getByLabelText('Titel')).toHaveFocus();
  });
});

describe('a meeting that is on the event already', () => {
  it('names who is invited there, and can be taken over', async () => {
    const [label, one] = words('Beim Anbieter eingeladen').concat(words('Ana'));
    const take = { does: 'take_over', account_id: 'vc', meeting: { id: 'm-1' } } as never;
    const [over] = words('Meeting übernehmen');
    const shown = there('Nicht von Aperio.', {
      invited: { label, lines: [one] },
      act: take,
      label: over,
    });
    const change = () => meetingDone('Meeting übernommen.', { shown: there() });
    await show({ shown, change });
    expect(screen.getByText('Ana').tabIndex).toBe(0);
    press('Meeting übernehmen');
    await waitFor(() => expect(button('Meeting entfernen')).toHaveFocus());
    expect(calls('change_meeting')[0].act).toEqual(take);
  });

  it('is looked for again where another part of the series is meant', async () => {
    const { answer, come } = late<Changed>();
    const host: Host = { shown: toMake(), change: () => answer };
    const { becomes, onLinked } = await show(host, { scope: 'occurrence' });
    press('Meeting erzeugen');
    await becomes({ scope: 'series' });
    host.shown = there('Für die ganze Serie wurde ein Meeting angelegt.');
    // That of the one date is not the series'.
    const event = anEvent();
    await come(meetingDone('Meeting angelegt.', { event, shown: there('Nur für diesen.') }));
    expect(await screen.findByText(/^Für die ganze Serie/)).toBeInTheDocument();
    expect(calls('event_meeting').map(({ on }) => on.scope)).toEqual([
      'occurrence',
      'series',
      'series',
    ]);
    expect(onLinked).toHaveBeenCalledTimes(1);
  });

  it('is not acted upon for another part of the series before that is looked for', async () => {
    const { answer, come } = late<unknown>();
    const { becomes } = await show({ shown: toMake(), change: () => meetingDone('Angelegt.') });
    h.invoke.mockImplementation(() => answer);
    await becomes({ scope: 'occurrence' });
    press('Meeting erzeugen');
    await act(async () => {});
    expect(calls('change_meeting')).toEqual([]);
    const [why] = words('Speichere ihn zuerst.');
    await come({ shown: { is: 'not_yet', why }, looks: false });
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('stays what it became, whatever a look from before finds', async () => {
    const { answer, come } = late<MeetingShown>();
    const change = () => meetingDone('Meeting entfernt.', { shown: toMake() });
    await show({ shown: there(), looks: true, found: () => answer, change });
    press('Meeting entfernen');
    await waitFor(() => expect(button('Meeting erzeugen')).toHaveFocus());
    await come(there());
    expect(screen.queryByRole('button', { name: 'Meeting entfernen' })).toBeNull();
  });

  it('tells whoever holds the event by its id that this changed', async () => {
    const heard = vi.fn();
    const stop = onSavedEventIdChange(heard);
    const event = anEvent({ id: 'S:A|ck2' });
    const change = () => meetingDone('Angelegt.', { event, was: 'S:A|ck1', shown: there() });
    await show({ shown: toMake(), change });
    press('Meeting erzeugen');
    await act(async () => {});
    const { calendar_id } = event;
    expect(heard.mock.calls).toEqual([
      [{ fromCalendar: calendar_id, from: 'S:A|ck1', toCalendar: calendar_id, to: event.id }],
    ]);
    stop();
  });

  it('shows what was looked for last, whatever comes later', async () => {
    const { answer, come } = late<MeetingShown>();
    const host: Host = { shown: toMake(), looks: true, found: () => answer };
    const { becomes } = await show(host);
    Object.assign(host, { looks: false, shown: there('Das der zweiten.') });
    await becomes({ on: stored('e2') });
    await come(there('Das der ersten.'));
    expect(screen.getByText('Das der zweiten.')).toBeInTheDocument();
    expect(screen.queryByText('Das der ersten.')).toBeNull();
  });
});
