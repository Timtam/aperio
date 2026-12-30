import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
  fromFile,
  goesIn,
  importChosen,
  importList,
  importRowText,
  importWaits,
  importedAs,
  lastUsedNow,
  keepLastUsed,
  openCalendarFile,
  UNASKED,
  type FileIntoCalendar,
  type ImportList,
  installHost,
} from './index';
import { hostThat } from './testing/host';
import i18n from './testing/i18n';
import {
  cameIn,
  goes,
  HELD,
  IMPORT_LOSES,
  imported,
  inFile,
  looked,
  opened,
  REFUSED,
} from './testing/fileImport';
import { words } from './testing/removals';
import { settingsHost } from './testing/settingsHost';
import { soon } from './testing/soon';
import { asksFirst } from './testing/taskActions';

const t = (key: string, values?: Record<string, unknown>) => i18n.t(key, values);
const THREE = [imported('Chorprobe'), imported('Yoga'), imported('Kino')];

/** What the host answers, by the name of the call. */
const answers: Record<string, (taken: never) => unknown> = {};
beforeEach(() => {
  for (const name of Object.keys(answers)) delete answers[name];
  asked = [];
  installHost((name, taken) => {
    asked.push([name, JSON.parse(taken)]);
    return hostThat({ ...settingsHost, ...answers })(name, taken);
  });
});
let asked: [string, unknown][] = [];
const calls = (name: string) => asked.flatMap(([call, taken]) => (call === name ? [taken] : []));

/** Until everything the host answered by now has arrived. */
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

/** The three on their way into a calendar that makes `rows` of them. */
async function into(rows = [goes(), goes(), goes()], more?: Parameters<typeof looked>[1]) {
  answers.look_into_calendar = ({ events }: { events: unknown[] }) =>
    looked(rows.slice(rows.length - events.length), more);
  const list = importList(THREE);
  list.into('home');
  await settled();
  return list;
}

/** The titles of those that go in. */
const chosen = (list: ImportList) =>
  THREE.filter((_, index) => goesIn(list.read(), index)).map(({ title }) => title);

describe('a list of events from a file', () => {
  it('knows what they become once the calendar was asked', async () => {
    const heard = vi.fn();
    answers.look_into_calendar = () => looked([goes(), goes(), goes()], { notes: ['Ohne Gäste.'] });
    const list = importList(THREE);
    list.onChange(heard);
    expect(list.read().calendarId).toBeNull();
    list.into('home');
    expect(list.read()).toMatchObject({ calendarId: 'home', rows: null });
    expect(importWaits(list, 'Privat', t)).toMatch(/Privat/);
    await settled();
    expect(importWaits(list, 'Privat', t)).toBeNull();
    expect(list.read().notes).toEqual([words('Ohne Gäste.')]);
    expect(chosen(list)).toEqual(['Chorprobe', 'Yoga', 'Kino']);
    expect(heard).toHaveBeenCalledTimes(2);
  });

  it('never takes what one calendar answered for what another does', async () => {
    const waiting: ((answer: FileIntoCalendar) => void)[] = [];
    answers.look_into_calendar = () => new Promise((resolve) => waiting.push(resolve));
    const list = importList(THREE);
    list.into('home');
    list.into('work');
    await settled();
    waiting[1](looked([goes(), HELD, goes()]));
    waiting[0](looked([HELD, HELD, HELD], { said: 'Alle schon da.' }));
    await settled();
    expect(list.read().calendarId).toBe('work');
    expect(chosen(list)).toEqual(['Chorprobe', 'Kino']);
    expect(list.takeNews()).toBeNull();
  });

  it('leaves out what is there already, until you want a copy of it', async () => {
    const list = await into([goes(), HELD, goes()]);
    const text = () => importRowText(inFile('Yoga'), 1, list.read(), t, 'de');
    expect(chosen(list)).toEqual(['Chorprobe', 'Kino']);
    expect(text()).toBe('Yoga, steht schon dort');
    list.toggle(1);
    expect(chosen(list)).toEqual(['Chorprobe', 'Yoga', 'Kino']);
    expect(text()).toBe('Yoga, kommt als Kopie');
    // Another calendar has its own copies, but what you left out stays out.
    list.toggle(0);
    list.into('work');
    await settled();
    expect(chosen(list)).toEqual(['Kino']);
  });

  it('says why one cannot go in, and leaves it out', async () => {
    const list = await into([goes(), REFUSED, goes()]);
    expect(list.toggle(1)).toEqual(REFUSED.refused);
    expect(chosen(list)).toEqual(['Chorprobe', 'Kino']);
    // A calendar that takes it has it chosen again.
    answers.look_into_calendar = () => looked([goes(), goes(), goes()]);
    list.into('work');
    await settled();
    expect(chosen(list)).toEqual(['Chorprobe', 'Yoga', 'Kino']);
  });

  it('tells once what a calendar brings, and nothing new after some arrived', async () => {
    const list = await into([goes(), HELD, goes()], { said: 'Einer steht schon dort.' });
    expect(list.takeNews()).toEqual(words('Einer steht schon dort.'));
    expect(list.takeNews()).toBeNull();
    list.arrived(new Map([[0, 'in_part']]));
    // The rest is asked about anew, and shows as it was meanwhile.
    expect(list.read().rows).not.toBeNull();
    await settled();
    const [, second] = calls('look_into_calendar') as { events: { title: string }[] }[];
    expect(second.events.map(({ title }) => title)).toEqual(['Yoga', 'Kino']);
    expect(list.takeNews()).toBeNull();
    expect(chosen(list)).toEqual(['Kino']);
    expect(importRowText(inFile('Chorprobe'), 0, list.read(), t, 'de')).toMatch(
      /^Chorprobe, vielleicht nicht ganz/,
    );
  });

  it('says why nobody knows, and asks once more', async () => {
    answers.look_into_calendar = () => Promise.reject({ code: 'internal', message: 'locked' });
    const list = importList(THREE);
    list.into('home');
    await settled();
    expect(importWaits(list, 'Privat', t)).toMatch(/locked/);
    answers.look_into_calendar = () => looked([goes(), goes(), goes()]);
    list.into('home');
    await settled();
    expect(importWaits(list, 'Privat', t)).toBeNull();
    list.into('home');
    expect(calls('look_into_calendar')).toHaveLength(2);
  });

  it('knows of an editor’s one event whether it is new before it is asked', async () => {
    const theirs = imported('Projekt', { organizer: 'erika@example.org' });
    expect(importedAs(importList([imported('Kino')]))).toBe('new');
    const list = importList([theirs]);
    expect([importedAs(list), fromFile(list)]).toEqual([null, null]);
    answers.look_into_calendar = () => looked([goes({ into: 'invitation' })]);
    list.into('home');
    await settled();
    expect(fromFile(list)).toEqual({ event: theirs, into: 'invitation', held: 'no' });
  });
});

describe('importing the chosen ones', () => {
  const wait = (_: boolean, call: () => Promise<never>) => call();
  const yes = { ask: async () => 'yes', done: () => {} };

  it('hands them over with what they become, and marks what arrived', async () => {
    const stop = keepLastUsed();
    const list = await into([goes(), HELD, REFUSED]);
    list.toggle(1);
    const done = cameIn('Einer fehlt.', ['whole', 'in_part', 'not'], 'partly');
    answers.import_events = () => done;
    const told = await importChosen(list, t, 'de', UNASKED, wait);
    expect(told).toMatchObject({ said: 'Einer fehlt.', stands: 'partly' });
    // The one that cannot go in is handed over too: the host says that it stays out.
    expect(calls('import_events')).toEqual([
      expect.objectContaining({
        events: {
          calendar_id: 'home',
          language: 'de',
          events: THREE.map((event, at) => ({ event, into: 'new', held: at === 1 ? 'yes' : 'no' })),
        },
      }),
    ]);
    expect([...list.read().came]).toEqual([
      [0, 'whole'],
      [1, 'in_part'],
    ]);
    await soon(() => expect(lastUsedNow().calendars).toBe('home'));
    stop();
  });

  it('writes nothing where you do not agree', async () => {
    const list = await into();
    answers.import_events = asksFirst(IMPORT_LOSES, cameIn('Da.', ['whole', 'whole', 'whole']));
    const no = { ask: async () => null, done: () => {} };
    expect(await importChosen(list, t, 'de', no, wait)).toBeNull();
    expect(calls('import_events')).toHaveLength(1);
    expect(list.read().came.size).toBe(0);
    expect((await importChosen(list, t, 'de', yes, wait))?.said).toBe('Da.');
    expect(list.read().came.size).toBe(3);
  });

  it('imports what was asked about, whatever is chosen meanwhile', async () => {
    const list = await into();
    answers.import_events = asksFirst(IMPORT_LOSES, cameIn('Da.', ['whole', 'whole', 'whole']));
    const asker = {
      ask: async () => {
        list.toggle(0);
        list.into('work');
        return 'yes';
      },
      done: () => {},
    };
    await importChosen(list, t, 'de', asker, wait);
    for (const { events } of calls('import_events') as {
      events: { calendar_id: string; events: unknown[] };
    }[]) {
      expect([events.calendar_id, events.events.length]).toEqual(['home', 3]);
    }
  });

  it('writes nothing before it is known what they become', async () => {
    answers.look_into_calendar = () => new Promise(() => {});
    const list = importList(THREE);
    expect(await importChosen(list, t, 'de', yes, wait)).toBeNull();
    list.into('home');
    expect(await importChosen(list, t, 'de', yes, wait)).toBeNull();
    expect(calls('import_events')).toEqual([]);
  });
});

describe('opening a file', () => {
  it('gives its events and what there is to say of it', async () => {
    const chor = inFile('Chorprobe');
    answers.open_calendar_file = () => opened([chor], 'Eine Aufgabe bleibt draußen.');
    const file = { from: { path: 'C:/export.ics' } };
    expect(await openCalendarFile(file, t, 'de')).toEqual({
      events: [chor],
      said: 'Eine Aufgabe bleibt draußen.',
      inVain: false,
    });
    expect(calls('open_calendar_file')).toEqual([{ file }]);
  });

  it('says why nothing came of it', async () => {
    answers.open_calendar_file = () => Promise.reject({ code: 'internal', message: 'locked' });
    const file = await openCalendarFile({ from: { path: 'x.ics' } }, t, 'de');
    expect(file).toMatchObject({ events: [], inVain: true });
    expect(file.said).toMatch(/locked/);
  });
});
