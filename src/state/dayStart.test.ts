import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  dayStartActions,
  type DayStartReview,
  type HostDoor,
  installHost,
  openReview,
  type ReviewShown,
  type ReviewTold,
  reviewSections,
  rowSaid,
} from '@aperio/shared';

import i18n from '../i18n';
import { REMINDERS, reviewOf, row, slipped } from '@aperio/shared/testing/dayStart';
import { hostThat } from '@aperio/shared/testing/host';
import { words } from '@aperio/shared/testing/removals';

/** What a review says and shows as you go through it, on both apps alike. */

const t = (key: string, values?: Record<string, unknown>): string =>
  i18n.getFixedT('de')(key, values as never) as unknown as string;

const ALL_HANDLED = 'Alle Einträge bearbeitet.';
const REMINDERS_ONLY = t('dialogs.dayStartReview.hintRemindersOnly');
const LATER = 'Bis später.';
/** What it told the host, but for its reads. */
let told: string[];

/** What the host has open, or why it cannot be read. */
let held: DayStartReview | Error;
/** Reads wait until they are let go. */
let gates: (() => void)[] | null;
let before: HostDoor | null;

beforeEach(() => {
  held = reviewOf();
  gates = null;
  told = [];
  before = installHost(
    hostThat({
      day_start_review: async () => {
        const now = held;
        if (gates) await new Promise<void>((resolve) => gates?.push(resolve));
        if (now instanceof Error) throw now;
        return now;
      },
      put_off_review: () => {
        told.push('later');
        return words(LATER);
      },
      end_review: () => void told.push('over'),
    }),
  );
});

afterEach(() => {
  installHost(before);
  vi.useRealTimers();
});

/** A review on a surface that reads again whenever tasks have changed. */
function aReview({ lead = '', opensOnHint = false } = {}) {
  const said: string[] = [];
  const seen = { shown: null as ReviewShown | null, closed: 0, leads: 0, reads: null as unknown };
  const review = openReview({ lead, opensOnHint }, () => ({
    t,
    actions: dayStartActions(t, 'de', { press: vi.fn(), remove: vi.fn() }),
    show: (shown) => {
      seen.shown = shown;
    },
    say: (words) => said.push(words),
    leadSaid: () => {
      seen.leads += 1;
    },
    close: () => {
      seen.closed += 1;
      review.leave();
    },
    changed: () => {
      seen.reads = review.read();
    },
  }));
  const titles = () => {
    const { overdue = [], slipped: carried = [] } = seen.shown?.left ?? {};
    return [...overdue, ...carried].map(({ task }) => task.title);
  };
  /** It is done, and read again: the host has only `left` afterwards. */
  const does = async (told: ReviewTold | null, left: DayStartReview | Error = held) => {
    await review.act(async () => {
      held = left;
      return told;
    });
    await seen.reads;
  };
  return { review, said, seen, titles, does };
}

const done = (title: string): ReviewTold => ({
  said: `${title} ist erledigt.`,
  stands: 'whole',
  gone: [title],
});
const failed = (said = 'Das hat nicht geklappt.'): ReviewTold => ({
  said,
  stands: 'nothing',
  gone: [],
});

describe('a review on opening', () => {
  it('says what the start of the day did, once, and says so', async () => {
    held = slipped('Müll');
    const { review, said, seen, titles } = aReview({ lead: 'Eine Aufgabe auf heute gelegt.' });
    await review.read();
    await review.read();
    expect(said).toEqual(['Eine Aufgabe auf heute gelegt.']);
    expect(seen.leads).toBe(1);
    expect(titles()).toEqual(['Müll']);
  });

  it('says that there is nothing to decide where only reminders are there', async () => {
    held = reviewOf({ reminders: REMINDERS });
    const { review, said } = aReview({ lead: 'Zwei verschoben.' });
    await review.read();
    expect(said).toEqual([`Zwei verschoben. ${REMINDERS_ONLY}`]);
  });

  it('leaves that to the focus where that goes to the hint', async () => {
    held = reviewOf({ reminders: REMINDERS });
    const { review, said } = aReview({ opensOnHint: true });
    await review.read();
    expect(said).toEqual([]);
  });

  it('says so and closes where nothing is open any more', async () => {
    const { review, said, seen } = aReview({ lead: 'Zwei verschoben.' });
    await review.read();
    expect(said).toEqual([`Zwei verschoben. ${ALL_HANDLED}`]);
    expect([seen.closed, told]).toEqual([1, ['over']]);
    expect(seen.shown?.notice ?? null).toBeNull();
  });

  it('shows why it cannot be read, behind what the start of the day did', async () => {
    held = new Error('kaputt');
    const { review, said, seen } = aReview({ lead: 'Zwei verschoben.' });
    await review.read();
    expect(seen.shown?.notice).toBe(
      'Zwei verschoben. Das hat nicht geklappt: in Aperio ist ein Fehler aufgetreten (kaputt).',
    );
    expect(said).toEqual([]);
    expect(seen.closed).toBe(0);
  });

  it('shows what it read before where it cannot be read again', async () => {
    held = slipped('Müll');
    const { review, said, seen, titles } = aReview();
    await review.read();
    held = new Error('kaputt');
    await review.read();
    expect(titles()).toEqual(['Müll']);
    expect(seen.shown?.notice).toBeNull();
    expect(said).toEqual([]);
  });

  it('takes the last read, whichever answers first', async () => {
    gates = [];
    const { review, titles } = aReview();
    held = slipped('Müll', 'Post');
    const before = review.read();
    held = slipped('Post');
    const after = review.read();
    await vi.waitFor(() => expect(gates).toHaveLength(2));
    gates[1]();
    await after;
    gates[0]();
    await before;
    expect(titles()).toEqual(['Post']);
  });
});

describe('something you decide in it', () => {
  it('is said once the review was read after it', async () => {
    held = slipped('Müll', 'Post');
    const { review, said, seen, titles, does } = aReview();
    await review.read();
    gates = [];
    const acting = does(done('Müll'), slipped('Post'));
    await vi.waitFor(() => expect(gates).toHaveLength(1));
    expect(seen.shown?.isBusy).toBe(true);
    expect(said).toEqual([]);
    gates[0]();
    await acting;
    expect(said).toEqual(['Müll ist erledigt.']);
    expect(titles()).toEqual(['Post']);
    expect(seen.shown?.isBusy).toBe(false);
  });

  it('is gone for good, also where the provider still has the task as it was', async () => {
    held = slipped('Müll', 'Post');
    const { review, titles, does } = aReview();
    await review.read();
    await does(done('Müll'));
    expect(titles()).toEqual(['Post']);
  });

  it('closes the review with the last one', async () => {
    held = slipped('Müll');
    const { review, said, seen, does } = aReview();
    await review.read();
    await does(done('Müll'));
    expect(said).toEqual([`Müll ist erledigt. ${ALL_HANDLED}`]);
    expect(seen.closed).toBe(1);
  });

  it('leaves it open for what you are reminded of', async () => {
    held = reviewOf({ slipped: [row('Müll')], reminders: REMINDERS });
    const { review, said, seen, does } = aReview();
    await review.read();
    await does(done('Müll'));
    expect(said).toEqual([`Müll ist erledigt. ${ALL_HANDLED}`]);
    expect(seen.closed).toBe(0);
    expect(seen.shown?.left?.holds).toBe('reminders');
  });

  it('keeps a row whose change failed, and says why', async () => {
    held = slipped('Müll');
    const { review, said, titles, does } = aReview();
    await review.read();
    await does(failed());
    expect(said).toEqual(['Das hat nicht geklappt.']);
    expect(titles()).toEqual(['Müll']);
  });

  it('keeps a failure on screen that would go with the review', async () => {
    held = slipped('Müll');
    const { review, said, seen, does } = aReview();
    await review.read();
    await does({ said: 'Nur zum Teil.', stands: 'partly', gone: ['Müll'] });
    expect(seen.shown?.notice).toBe(`Nur zum Teil. ${ALL_HANDLED}`);
    expect(said).toEqual([]);
    expect(seen.closed).toBe(0);
  });

  it('keeps it there too where what it did turns up a little later', async () => {
    held = slipped('Müll');
    const { review, seen, does } = aReview();
    await review.read();
    await does(failed());
    held = reviewOf();
    await review.read();
    expect(seen.shown?.notice).toBe(`Das hat nicht geklappt. ${ALL_HANDLED}`);
    expect(seen.closed).toBe(0);
  });

  it('closes where the last task goes long after a failure', async () => {
    held = slipped('Müll');
    const { review, said, seen, does } = aReview();
    await review.read();
    await does(failed());
    const now = Date.now();
    vi.spyOn(Date, 'now').mockReturnValue(now + 60_000);
    held = reviewOf();
    await review.read();
    vi.mocked(Date.now).mockRestore();
    expect(said).toEqual(['Das hat nicht geklappt.', ALL_HANDLED]);
    expect(seen.closed).toBe(1);
  });

  it('is said even where the review cannot be read after it', async () => {
    held = slipped('Müll', 'Post');
    const { review, said, titles, does } = aReview();
    await review.read();
    await does(done('Müll'), new Error('kaputt'));
    expect(said).toEqual(['Müll ist erledigt.']);
    expect(titles()).toEqual(['Post']);
  });

  it('changes nothing where its question was left without an answer', async () => {
    held = slipped('Müll');
    const { review, said, seen, titles, does } = aReview();
    await review.read();
    await does(null);
    expect(seen.reads).toBeNull();
    expect(seen.shown?.isBusy).toBe(false);
    expect(titles()).toEqual(['Müll']);
    expect(said).toEqual([]);
  });

  /** One that waits, as for a question or a slow account. */
  const waiting = (review: { act: (acts: () => Promise<ReviewTold | null>) => Promise<void> }) => {
    let finish = (_told: ReviewTold | null) => {};
    const over = review.act(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    return (told: ReviewTold | null) => {
      finish(told);
      return over;
    };
  };

  it('is told to its end, also where all is handled before', async () => {
    held = slipped('Müll');
    const { review, said, seen } = aReview();
    await review.read();
    const ends = waiting(review);
    // Its own row is written, and what is below it is not yet.
    held = reviewOf();
    await review.read();
    expect([said, seen.closed]).toEqual([[], 0]);
    await ends({ said: 'Nur zum Teil.', stands: 'partly', gone: ['Müll'] });
    await seen.reads;
    expect(seen.shown?.notice).toBe(`Nur zum Teil. ${ALL_HANDLED}`);
  });

  it('shows what went meanwhile where nothing came of it', async () => {
    held = slipped('Müll', 'Post');
    const { review, titles } = aReview();
    await review.read();
    const ends = waiting(review);
    held = slipped('Post');
    await review.read();
    expect(titles()).toEqual(['Müll', 'Post']);
    await ends(null);
    expect(titles()).toEqual(['Post']);
  });

  it('goes one at a time', async () => {
    held = slipped('Müll', 'Post');
    const { review, does } = aReview();
    await review.read();
    const ends = waiting(review);
    const second = vi.fn();
    await review.act(second);
    expect(second).not.toHaveBeenCalled();
    await ends(null);
    await does(null);
  });
});

describe('a review you leave', () => {
  it('says when it comes again', async () => {
    held = slipped('Müll');
    const { review, said, seen } = aReview();
    await review.read();
    await review.putOff();
    expect(said).toEqual([LATER]);
    expect([seen.closed, told]).toEqual([1, ['later']]);
  });

  it('says first what you did last, and what the start of the day did', async () => {
    gates = [];
    held = slipped('Müll');
    const { review, said, seen } = aReview({ lead: 'Zwei verschoben.' });
    void review.act(async () => done('Müll'));
    await vi.waitFor(() => expect(gates).toHaveLength(1));
    await review.putOff();
    gates[0]();
    await seen.reads;
    expect(said).toEqual([`Zwei verschoben. Müll ist erledigt. ${LATER}`]);
    expect(seen.closed).toBe(1);
  });

  it('has nothing to say of reminders you have read', async () => {
    held = reviewOf({ reminders: REMINDERS });
    const { review, said, seen } = aReview({ opensOnHint: true });
    await review.read();
    review.acknowledge();
    expect(said).toEqual([]);
    expect([seen.closed, told]).toEqual([1, ['over']]);
  });

  it('comes again where it was left before it showed anything', () => {
    const { review, seen } = aReview();
    review.acknowledge();
    expect([seen.closed, told]).toEqual([1, []]);
  });

  it('still says what comes back after it is gone', async () => {
    held = slipped('Müll');
    const { review, said, does } = aReview();
    await review.read();
    const acting = does(done('Müll'));
    review.leave();
    await acting;
    expect(said).toEqual(['Müll ist erledigt.']);
  });

  it('goes on where it was only taken down for a moment', async () => {
    held = slipped('Müll');
    const { review, titles } = aReview();
    const first = review.read();
    review.leave();
    await Promise.all([first, review.read()]);
    expect(titles()).toEqual(['Müll']);
  });
});

describe('the buttons of a review', () => {
  const shown = reviewOf({ overdue: [row('Steuer')], slipped: [row('Müll'), row('Post')] });
  const left = { ...shown, holds: 'decisions' as const };
  const [steuer] = shown.overdue.map(({ task }) => task);
  const [muell, post] = shown.slipped.map(({ task }) => task);
  const DECIDED = { said: words('Ja.'), stands: 'whole', gone: ['Müll'] };

  function buttons(answer: () => unknown = () => DECIDED) {
    const decided: unknown[] = [];
    installHost(
      hostThat({
        decide_in_review: ({ decision }) => {
          decided.push(decision);
          return answer();
        },
      }),
    );
    const told = { said: 'Erledigt.', stands: 'whole' as const, task: null, toCreate: [] };
    const press = vi.fn(async () => told);
    const remove = vi.fn(async () => null);
    const actions = dayStartActions(t, 'de', { press, remove });
    const begin = vi.fn(() => null);
    const sections = reviewSections(left, t, actions, begin);
    return { decided, press, remove, begin, sections };
  }

  it('decide about one task', async () => {
    const { decided, press, sections } = buttons();
    const [byDeadline, byDay] = [sections.deadlines, sections.carryOver];
    expect(byDeadline?.each.map(({ label }) => label)).toEqual([
      'Erledigt',
      'Frist auf heute',
      'Zurück in Backlog',
      'Löschen',
    ]);
    expect(byDay?.each.map(({ label }) => label)).toEqual([
      'Heute',
      'Morgen',
      'Backlog',
      'Erledigt',
      'Löschen',
    ]);
    await byDeadline?.each[1].act(steuer);
    await byDeadline?.each[2].act(steuer);
    for (const { act } of byDay?.each.slice(0, 3) ?? []) await act(muell);
    expect(decided).toEqual([
      { decision: 'due_today', task: steuer },
      { decision: 'undate', task: steuer },
      { decision: 'carry', task: muell, to: 'today' },
      { decision: 'carry', task: muell, to: 'tomorrow' },
      { decision: 'carry', task: muell, to: 'backlog' },
    ]);
    expect(await byDay?.each[3].act(muell)).toEqual({
      said: 'Erledigt.',
      stands: 'whole',
      gone: ['Müll'],
    });
    expect(press).toHaveBeenCalledWith(muell, 'completed');
  });

  it('decide about all of a section', async () => {
    const { decided, sections } = buttons();
    await sections.deadlines?.all[0].act([steuer]);
    for (const { act } of sections.carryOver?.all ?? []) await act([muell, post]);
    expect(decided).toEqual([
      { decision: 'all', tasks: [steuer], act: 'done' },
      { decision: 'all', tasks: [muell, post], act: 'today' },
      { decision: 'all', tasks: [muell, post], act: 'backlog' },
    ]);
  });

  it('delete nothing while something else is asked', async () => {
    const { begin, remove, sections } = buttons();
    expect(await sections.carryOver?.each[4].act(muell)).toBeNull();
    expect(begin).toHaveBeenCalledOnce();
    expect(remove).not.toHaveBeenCalled();
  });

  it('say why a decision did not get through, and keep its row', async () => {
    const { sections } = buttons(() => {
      throw new Error('kaputt');
    });
    expect(await sections.carryOver?.each[0].act(muell)).toEqual({
      said: 'Das hat nicht geklappt: in Aperio ist ein Fehler aufgetreten (kaputt).',
      stands: 'nothing',
      gone: [],
    });
  });

  it('are not there without a task to decide on', () => {
    const { sections } = buttons();
    expect(sections.deadlines?.heading).toBe('Verpasste Deadline (1)');
    const none = reviewSections(
      { ...reviewOf(), holds: 'nothing' },
      t,
      dayStartActions(t, 'de', { press: vi.fn(), remove: vi.fn() }),
      () => null,
    );
    expect(none).toEqual({ deadlines: null, carryOver: null });
  });
});

describe('a row of a review', () => {
  it('says its title, its priority, why it is there, and that it waits', () => {
    const waits = row('Müll', 'Eingeplant für gestern', { pending: 'not_sent' });
    expect(rowSaid(waits, t, 'de', ', hohe Priorität')).toBe(
      'Müll, hohe Priorität, Eingeplant für gestern, noch nicht gesendet',
    );
    expect(rowSaid(row('Post'), t, 'de')).toBe('Post, gestern');
  });
});
