// Bringing a calendar file in (DESIGN-file-import.md): what is in it
// (`aperio_host::calls::files`), and its events on their way into a calendar
// (`cal_core::import_into`, `host_core::event_import`).

import { acting, type Became } from './acting';
import { coreDoor } from './core';
import { errorMessage, writeFailedSaid } from './errors';
import type { Waits } from './eventActions';
import type { CalendarFile } from './generated/CalendarFile';
import type { CameIn } from './generated/CameIn';
import type { EventInFile } from './generated/EventInFile';
import type { EventsImported } from './generated/EventsImported';
import type { FileIntoCalendar } from './generated/FileIntoCalendar';
import type { FileOpened } from './generated/FileOpened';
import type { FromFile } from './generated/FromFile';
import type { GoesInto } from './generated/GoesInto';
import type { ImportFormat } from './generated/ImportFormat';
import type { ImportedAs } from './generated/ImportedAs';
import type { ImportedEvent } from './generated/ImportedEvent';
import type { Message } from './generated/Message';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import { say } from './say';
import type { Asker } from './steps';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type { CameIn, EventInFile, EventsImported, FileIntoCalendar, FileOpened, GoesInto };

/** The most an import reads, in bytes (`host_core::file_import::
 *  MAX_IMPORT_BYTES`). A surface that hands the host a file's bytes hands at
 *  most one past it: enough for the host to call the file too large, without
 *  reading the rest of a large one. */
export const IMPORT_MAX_BYTES = 25 * 1024 * 1024;

/** The files this build can import, named in `language`. */
export const fileImportFormats = (language: string): Promise<ImportFormat[]> =>
  hostCall('file_import_formats', { lang: language });

/** What a calendar file holds. */
export interface OpenedFile {
  events: EventInFile[];
  /** What there is to say of it; without an event also why there is none. */
  said: string;
  /** It brought nothing at all. */
  inVain: boolean;
}

/** Open a calendar file, and enter the guests' answers in it. */
export async function openCalendarFile(
  file: CalendarFile,
  t: Translate,
  language: string,
): Promise<OpenedFile> {
  try {
    const { events, said, in_vain } = await hostCall('open_calendar_file', { file });
    return { events, said: say(said, t, language), inVain: in_vain };
  } catch (err) {
    return notOpened(err, t);
  }
}

/** No file came of it, for the reason thrown; `file` where its name is known. */
export const notOpened = (err: unknown, t: Translate, file?: string): OpenedFile => ({
  events: [],
  said:
    file === undefined
      ? writeFailedSaid(err, t)
      : t('fileImport.failed', { file, reason: errorMessage(err) }),
  inVain: true,
});

/** Where the events of a file are on their way into a calendar. */
export interface ImportState {
  calendarId: string | null;
  /** What each that is still to come becomes there, by its place in the file; `null` while
   *  that is asked. */
  rows: ReadonlyMap<number, GoesInto> | null;
  /** What there is to say of the calendar and them. */
  notes: readonly Message[];
  /** Why nobody can tell what they become. */
  problem: { reason: unknown } | null;
  /** Those taken out by hand. */
  leftOut: ReadonlySet<number>;
  /** Of those the calendar has already, the ones that go in as a copy all the same. */
  copies: ReadonlySet<number>;
  /** Those that arrived. One that may stand there in part is not offered again either: once
   *  more would make it twice (decision 277). */
  came: ReadonlyMap<number, CameIn>;
  /** What the calendar chosen last brought and nobody was told yet. */
  news: Message | null;
}

/** The events of a file, and what becomes of them. */
export interface ImportList {
  readonly events: readonly ImportedEvent[];
  read(): ImportState;
  onChange(listener: () => void): () => void;
  /** They go into this calendar. */
  into(calendarId: string): void;
  /** One is taken in or out; the reason where the calendar cannot take it. */
  toggle(index: number): Message | null;
  arrived(came: ReadonlyMap<number, CameIn>): void;
  /** The news, once. */
  takeNews(): Message | null;
}

export function importList(events: readonly ImportedEvent[]): ImportList {
  let state: ImportState = {
    calendarId: null,
    rows: null,
    notes: [],
    problem: null,
    leftOut: new Set(),
    copies: new Set(),
    came: new Map(),
    news: null,
  };
  const listeners = new Set<() => void>();
  const put = (change: Partial<ImportState>) => {
    state = { ...state, ...change };
    for (const listener of [...listeners]) listener();
  };

  let asked = 0;
  const look = async (calendarId: string) => {
    const turn = ++asked;
    // Asked once more after some arrived, it tells nothing new.
    const isNew = state.rows === null;
    const left = events.flatMap((_, index) => (state.came.has(index) ? [] : [index]));
    try {
      const { rows, notes, said } = await hostCall('look_into_calendar', {
        calendar_id: calendarId,
        events: left.map((index) => events[index]),
        language: coreDoor().languageTag(),
      });
      if (turn !== asked) return;
      const news = isNew && said.length > 0 ? said : state.news;
      put({ rows: new Map(left.map((index, at) => [index, rows[at]])), notes, news });
    } catch (reason) {
      if (turn === asked && isNew) put({ problem: { reason } });
    }
  };

  const swapped = (set: ReadonlySet<number>, index: number) => {
    const next = new Set(set);
    if (!next.delete(index)) next.add(index);
    return next;
  };

  return {
    events,
    read: () => state,
    onChange(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    into(calendarId) {
      if (calendarId === state.calendarId && state.problem === null) return;
      const fresh = { rows: null, notes: [], problem: null, news: null };
      put({ ...fresh, calendarId, copies: new Set() });
      void look(calendarId);
    },
    toggle(index) {
      const row = state.rows?.get(index);
      if (row?.refused) return row.refused;
      if (row?.held === 'yes') put({ copies: swapped(state.copies, index) });
      else put({ leftOut: swapped(state.leftOut, index) });
      return null;
    },
    arrived(came) {
      const { calendarId } = state;
      put({ came: new Map([...state.came, ...came]) });
      if (calendarId !== null && state.problem === null) void look(calendarId);
    },
    takeNews() {
      const { news } = state;
      if (news !== null) state = { ...state, news: null };
      return news;
    },
  };
}

/** Whether an event is chosen, though the calendar may not take it. */
function isChosen({ rows, came, copies, leftOut }: ImportState, index: number): boolean {
  if (came.has(index)) return false;
  return rows?.get(index)?.held === 'yes' ? copies.has(index) : !leftOut.has(index);
}

/** Whether an event goes in. */
export function goesIn(state: ImportState, index: number): boolean {
  return isChosen(state, index) && !state.rows?.get(index)?.refused;
}

/** What opens an event of a file in the editor: by its title, or when it is where it has
 *  none. */
export const importEditLabel = (
  { event, label }: EventInFile,
  t: Translate,
  language: string,
): string =>
  t('fileImport.list.editLabel', { title: event.title.trim() || say(label, t, language) });

/** How a list names an event of a file. */
export function importRowText(
  { label }: EventInFile,
  index: number,
  state: ImportState,
  t: Translate,
  language: string,
): string {
  const named = say(label, t, language);
  const came = state.came.get(index);
  if (came) {
    const word = came === 'whole' ? 'imported' : 'importedInPart';
    return `${named}, ${t(`fileImport.list.${word}`)}`;
  }
  const row = state.rows?.get(index);
  const notes = (goesIn(state, index) ? row?.notes_chosen : row?.notes) ?? [];
  return [named, ...notes.map((note) => say(note, t, language))].join(', ');
}

/** Why nothing can be imported yet; `null` where nothing is in the way. An editor's list
 *  has one event. */
export function importWaits(list: ImportList, calendar: string, t: Translate): string | null {
  const { calendarId, problem, rows } = list.read();
  if (calendarId === null) return t('fileImport.noCalendar');
  if (problem) return writeFailedSaid(problem.reason, t);
  if (rows !== null) return null;
  const key = list.events.length > 1 ? 'stillChecking' : 'editorStillChecking';
  return t(`fileImport.held.${key}`, { calendar });
}

/** What the one event of an editor's list becomes; `null` while that is asked. */
export function importedAs({ events, read }: ImportList): ImportedAs | null {
  return read().rows?.get(0)?.into ?? (events[0]?.organizer?.trim() ? null : 'new');
}

/** An event of the list, as it goes into the calendar; `null` while that is asked. */
export function fromFile({ events, read }: ImportList, index = 0): FromFile | null {
  const row = read().rows?.get(index);
  return row ? { event: events[index], into: row.into, held: row.held } : null;
}

/** Create those that are chosen in the calendar; `null` where you did not agree to it. */
export async function importChosen(
  list: ImportList,
  t: Translate,
  language: string,
  asker: Asker,
  write: Waits<EventsImported>['write'],
): Promise<Became<EventsImported> | null> {
  const state = list.read();
  const { calendarId, rows } = state;
  if (calendarId === null || rows === null) return null;
  const chosen = [...rows.keys()].filter((index) => isChosen(state, index));
  const events = {
    calendar_id: calendarId,
    events: chosen.flatMap((index) => fromFile(list, index) ?? []),
    language,
  };
  const told = await acting(t, language).asked((said, inSteps) => {
    const call = () => hostCall('import_events', { events, said });
    return said.go ? write(inSteps, call) : call();
  }, asker);
  const came = (told?.answer?.came ?? []).map((it, at) => [chosen[at], it] as const);
  const arrived = came.filter(([, it]) => it !== 'not');
  if (arrived.length > 0) {
    noteUsed('calendars', calendarId);
    list.arrived(new Map(arrived));
  }
  return told;
}
