// What the core answers to a calendar file, for tests of the surfaces that bring one in.
// What a calendar makes of its events and what is said of them is tested where it is
// decided: in `cal_core::import_into`, `cal_core::file_import` and `host_core::event_import`.

import type {
  CameIn,
  EventInFile,
  EventsImported,
  FileIntoCalendar,
  FileOpened,
  GoesInto,
  ImportedEvent,
  Question,
  Stands,
  Step,
} from '@aperio/shared';

import { words } from './removals';
import { question } from './taskActions';

export const imported = (title: string, more: Partial<ImportedEvent> = {}): ImportedEvent => ({
  title,
  start: '2026-11-18T13:00:00Z',
  end: '2026-11-18T14:00:00Z',
  all_day: false,
  reminders: [],
  attendees: [],
  ...more,
});

/** An event of a file, which a list calls by its title alone. */
export const inFile = (title: string, more: Partial<ImportedEvent> = {}): EventInFile => ({
  event: imported(title, more),
  label: words(title),
});

export const opened = (events: EventInFile[], said: string, in_vain = false): FileOpened => ({
  events,
  said: words(said),
  in_vain,
});

/** What an event becomes in a calendar: a new one, of which there is nothing to say. */
export const goes = (more: Partial<GoesInto> = {}): GoesInto => ({
  into: 'new',
  held: 'no',
  notes: [],
  notes_chosen: [],
  refused: null,
  kept: null,
  ...more,
});

/** One the calendar has already. */
export const HELD = goes({
  held: 'yes',
  notes: words('steht schon dort').map((one) => [one]),
  notes_chosen: words('kommt als Kopie').map((one) => [one]),
});

/** One the calendar cannot take. */
export const REFUSED = goes({
  notes: words('Zeitzone geht dort nicht').map((one) => [one]),
  refused: words('Der Kalender kann die Zeitzone nicht speichern.'),
});

export const looked = (
  rows: GoesInto[],
  { notes = [], said }: { notes?: string[]; said?: string } = {},
): FileIntoCalendar => ({
  rows,
  notes: notes.map(words),
  said: said === undefined ? [] : words(said),
});

/** Before an import that loses something. */
export const IMPORT_LOSES: Question = {
  ...question('import', 'Termine importieren?', 'yes', 'Etwas ginge verloren.'),
  then: { in_steps: false },
};

/** What became of the ones that went out, in order. */
export const cameIn = (
  said: string,
  came: CameIn[],
  stands: Stands = 'whole',
): Step<EventsImported> => ({ step: 'done', said: words(said), stands, came });
